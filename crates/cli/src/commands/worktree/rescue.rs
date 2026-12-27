//! Keeping a worktree's work before it is reused: what git says of the worktree, and the rescue
//! branch that saves whatever nothing else holds.
//!
//! A worktree in the middle of a rebase, a merge, a cherry-pick, a revert or a bisect is left as it
//! is: its state cannot be committed whole. Otherwise, when its tree has changes (untracked files
//! included, ignored ones not) or its `HEAD` is a commit no branch and no remote ref contains, a
//! new branch `yw/rescue/<name>-<UTC time>` is made at `HEAD` — so a branch the worktree is on is
//! never moved — and the changes are committed on it whole, without the repository's hooks, as the
//! member. A rescue answers the untracked files it committed, so that a stray dump or a credential
//! is seen before the branch is pushed. yw never pushes and never deletes a rescue branch.
//!
//! A rescue branch under the program's older name, `dibs/rescue/<name>-<time>`, is still one: every
//! listing of a worktree's rescue branches names both kinds. A new one is always made under
//! `yw/rescue/`.

use std::path::{Path, PathBuf};
use std::process::Command;

use time::{OffsetDateTime, UtcOffset};

use yw_client::api::Member;
use yw_client::paths::plain;
use yw_domain::worktree::WorktreeName;

/// The prefix of every rescue branch made.
pub const RESCUE_PREFIX: &str = "yw/rescue/";

/// The prefixes of every rescue branch listed: the one branches are made under, and the program's
/// older one.
pub const RESCUE_PREFIXES: [&str; 2] = [RESCUE_PREFIX, "dibs/rescue/"];

/// Why git could not tell or do what was asked of a worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitFailed {
    /// What it was asked to do.
    pub action: String,
    /// The worktree.
    pub dir: String,
}

impl GitFailed {
    /// What happened, as the end of a sentence: `git could not stage the work to rescue in …`.
    pub fn reason(&self) -> String {
        format!("git could not {} in {}", self.action, self.dir)
    }
}

/// Who a rescue commit is made as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Author {
    /// The name.
    pub name: String,
    /// The address.
    pub email: String,
}

impl Author {
    /// The member as a rescue commit's author: their name, and an address made of their handle
    /// that reaches nobody, for a worktree whose git knows no address of its own.
    pub fn of(member: &Member) -> Self {
        Self {
            name: member.display_name.to_string(),
            email: format!("{}@users.yw.invalid", member.handle),
        }
    }
}

/// The git of one worktree.
#[derive(Debug, Clone)]
pub struct WorktreeGit {
    dir: PathBuf,
}

/// What a rescue saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rescue {
    /// The rescue branch.
    pub branch: String,
    /// The untracked files committed onto it, as paths of the worktree, in git's order.
    pub untracked: Vec<String>,
}

impl Rescue {
    /// How many untracked files a rescue's notice names before it only counts the rest.
    pub const NAMED: usize = 5;

    /// What a notice says of the untracked files committed, when there were any: `It committed 7
    /// untracked files: a.sql, b.env, c, d, e and 2 more; look at them before you push the
    /// branch.`
    pub fn untracked_sentence(&self) -> Option<String> {
        let count = self.untracked.len();
        if count == 0 {
            return None;
        }
        let named = self.untracked[..count.min(Self::NAMED)].join(", ");
        let more = count.saturating_sub(Self::NAMED);
        let rest = if more == 0 {
            String::new()
        } else {
            format!(" and {more} more")
        };
        let (files, them) = if count == 1 {
            ("file", "it")
        } else {
            ("files", "them")
        };
        Some(format!(
            "It committed {count} untracked {files}: {named}{rest}; look at {them} before you push the branch."
        ))
    }
}

/// The files of a git directory that say an operation is under way, and its name.
const IN_PROGRESS: [(&str, &str); 6] = [
    ("rebase-merge", "a rebase"),
    ("rebase-apply", "a rebase"),
    ("MERGE_HEAD", "a merge"),
    ("CHERRY_PICK_HEAD", "a cherry-pick"),
    ("REVERT_HEAD", "a revert"),
    ("BISECT_LOG", "a bisect"),
];

impl WorktreeGit {
    /// Git run in the worktree at `dir`, which git and every failure name in its ordinary
    /// spelling.
    pub fn new(dir: &Path) -> Self {
        Self { dir: plain(dir) }
    }

    /// The operation under way in the worktree that keeps it from being committed whole, when
    /// one is.
    ///
    /// # Errors
    /// [`GitFailed`] when git cannot name the worktree's git directory.
    pub fn in_progress(&self) -> Result<Option<&'static str>, GitFailed> {
        let git_dir = self.text(
            &["rev-parse", "--absolute-git-dir"],
            "find its git directory",
        )?;
        let git_dir = PathBuf::from(git_dir.trim());
        Ok(IN_PROGRESS
            .iter()
            .find(|(file, _)| git_dir.join(file).exists())
            .map(|(_, what)| *what))
    }

    /// Whether the worktree holds work nothing else keeps: changes in its tree, or a `HEAD` that
    /// no branch and no remote ref contains.
    ///
    /// # Errors
    /// [`GitFailed`] when git cannot tell.
    pub fn needs_rescue(&self) -> Result<bool, GitFailed> {
        if self.is_dirty()? {
            return Ok(true);
        }
        let holders = self.text(
            &[
                "for-each-ref",
                "--count=1",
                "--contains",
                "HEAD",
                "--format=%(refname)",
                "refs/heads",
                "refs/remotes",
            ],
            "tell which refs contain HEAD",
        )?;
        Ok(holders.trim().is_empty())
    }

    /// Saves the worktree's work on a new rescue branch made at `HEAD`, its changes committed as
    /// `author`, and answers the branch and the untracked files committed.
    ///
    /// # Errors
    /// [`GitFailed`] when the branch or the commit cannot be made.
    pub fn rescue(
        &self,
        name: &WorktreeName,
        at: OffsetDateTime,
        author: &Author,
    ) -> Result<Rescue, GitFailed> {
        let dirty = self.is_dirty()?;
        let untracked = if dirty { self.untracked()? } else { Vec::new() };
        let branch = self.free_branch(&rescue_branch(name, at))?;
        self.text(&["switch", "-q", "-c", &branch], "make a rescue branch")?;
        if dirty {
            self.text(&["add", "-A", "--", "."], "stage the work to rescue")?;
            let message = format!("yw: rescued from {name} before reuse");
            self.text(
                &[
                    "-c",
                    &format!("user.name={}", author.name),
                    "-c",
                    &format!("user.email={}", author.email),
                    "-c",
                    "commit.gpgsign=false",
                    "commit",
                    "-q",
                    "--no-verify",
                    "-m",
                    &message,
                ],
                "commit the work to rescue",
            )?;
        }
        Ok(Rescue { branch, untracked })
    }

    /// The address git is set up with here, when it has one.
    pub fn email(&self) -> Option<String> {
        self.text(&["config", "user.email"], "read the address")
            .ok()
            .map(|email| email.trim().to_owned())
            .filter(|email| !email.is_empty())
    }

    /// The rescue branches made from the worktree `name`, under either prefix, by name.
    pub fn rescue_branches(&self, name: &WorktreeName) -> Vec<String> {
        let patterns = RESCUE_PREFIXES.map(|prefix| format!("refs/heads/{prefix}{name}-*"));
        let mut args = vec!["for-each-ref", "--format=%(refname:short)"];
        args.extend(patterns.iter().map(String::as_str));
        self.text(&args, "list the rescue branches")
            .map(|text| text.lines().map(str::to_owned).collect())
            .unwrap_or_default()
    }

    fn is_dirty(&self) -> Result<bool, GitFailed> {
        let status = self.text(
            &["status", "--porcelain", "--untracked-files=all"],
            "read the worktree's status",
        )?;
        Ok(!status.trim().is_empty())
    }

    /// The untracked files of the tree that git does not ignore.
    fn untracked(&self) -> Result<Vec<String>, GitFailed> {
        let listed = self.text(
            &["ls-files", "-z", "--others", "--exclude-standard"],
            "list the untracked files to rescue",
        )?;
        Ok(listed
            .split('\0')
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
            .collect())
    }

    /// `wanted`, or `wanted-2`, `wanted-3`, … when a branch of that name exists.
    fn free_branch(&self, wanted: &str) -> Result<String, GitFailed> {
        for n in 1..100 {
            let branch = if n == 1 {
                wanted.to_owned()
            } else {
                format!("{wanted}-{n}")
            };
            let exists = Command::new("git")
                .arg("-C")
                .arg(&self.dir)
                .args(["rev-parse", "--verify", "-q"])
                .arg(format!("refs/heads/{branch}"))
                .output()
                .map_err(|_| self.failed("look for a branch"))?;
            if !exists.status.success() {
                return Ok(branch);
            }
        }
        Err(self.failed("name a rescue branch"))
    }

    /// What git answers to `args`. It starts no upkeep of its own behind a commit: that would clear
    /// away the record of a worktree that is still being added.
    fn text(&self, args: &[&str], action: &str) -> Result<String, GitFailed> {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.dir)
            .args(["-c", "maintenance.auto=false", "-c", "gc.auto=0"])
            .args(args)
            .output()
            .map_err(|error| {
                tracing::debug!(error = %error, "git could not be started");
                self.failed(action)
            })?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
        }
        tracing::debug!(
            stderr = %String::from_utf8_lossy(&output.stderr),
            "git refused in a worktree"
        );
        Err(self.failed(action))
    }

    fn failed(&self, action: &str) -> GitFailed {
        GitFailed {
            action: action.to_owned(),
            dir: self.dir.display().to_string(),
        }
    }
}

/// The latest of the rescue `branches` of the worktree `name`, by the time in its name and not by
/// the whole name, whichever prefix it carries. When two share a time, the one under the prefix
/// branches are made under wins. A branch under no known prefix is not a rescue of `name`.
pub fn newest_rescue(name: &WorktreeName, branches: Vec<String>) -> Option<String> {
    branches
        .into_iter()
        .filter_map(|branch| {
            let (rank, time) = RESCUE_PREFIXES
                .iter()
                .enumerate()
                .find_map(|(rank, prefix)| {
                    let time = branch.strip_prefix(&format!("{prefix}{name}-"))?;
                    Some((RESCUE_PREFIXES.len() - rank, time.to_owned()))
                })?;
            Some(((time, rank), branch))
        })
        .max_by(|(left, _), (right, _)| left.cmp(right))
        .map(|(_, branch)| branch)
}

/// `yw/rescue/<name>-<yyyymmddThhmmss>`, the time in UTC.
pub fn rescue_branch(name: &WorktreeName, at: OffsetDateTime) -> String {
    let at = at.to_offset(UtcOffset::UTC);
    format!(
        "{RESCUE_PREFIX}{name}-{:04}{:02}{:02}T{:02}{:02}{:02}",
        at.year(),
        u8::from(at.month()),
        at.day(),
        at.hour(),
        at.minute(),
        at.second()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rescue(untracked: &[&str]) -> Rescue {
        Rescue {
            branch: "yw/rescue/worktree1-20260302T090507".to_owned(),
            untracked: untracked.iter().map(|path| (*path).to_owned()).collect(),
        }
    }

    /// Git's own upkeep clears away the record of a worktree that is still being added: here it
    /// would do so before the commit ends.
    #[test]
    fn a_rescue_leaves_a_worktree_somebody_is_still_adding() {
        let dir = tempfile::tempdir().unwrap();
        let git = WorktreeGit::new(dir.path());
        let author = Author {
            name: "Alice".to_owned(),
            email: "alice@example.com".to_owned(),
        };
        let name = WorktreeName::parse("worktree1").unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "maintenance.autoDetach", "false"],
        ] {
            git.text(args, "make the repository").unwrap();
        }
        let half_made = dir.path().join(".git/worktrees/somebody");
        std::fs::create_dir_all(&half_made).unwrap();
        std::fs::write(dir.path().join("round.rs"), "fn round() {}\n").unwrap();

        let saved = git.rescue(&name, OffsetDateTime::UNIX_EPOCH, &author);
        assert_eq!(saved.unwrap().untracked, ["round.rs"]);
        assert!(half_made.is_dir());
    }

    #[test]
    fn a_rescue_names_the_first_untracked_files_it_committed_and_counts_the_rest() {
        assert_eq!(rescue(&[]).untracked_sentence(), None);
        assert_eq!(
            rescue(&["dump.sql"]).untracked_sentence().unwrap(),
            "It committed 1 untracked file: dump.sql; look at it before you push the branch."
        );
        assert_eq!(
            rescue(&["a", "b", "c", "d", "e", "f", "g"])
                .untracked_sentence()
                .unwrap(),
            "It committed 7 untracked files: a, b, c, d, e and 2 more; look at them before you push the branch."
        );
    }

    #[test]
    fn the_newest_rescue_is_the_latest_by_time_under_either_prefix_and_the_new_prefix_wins_a_tie() {
        let name = WorktreeName::parse("worktree1").unwrap();
        let newest = |branches: &[&str]| {
            newest_rescue(&name, branches.iter().map(|b| (*b).to_owned()).collect())
        };
        assert_eq!(
            newest(&[
                "yw/rescue/worktree1-20260110T080000",
                "dibs/rescue/worktree1-20260210T080000",
            ])
            .as_deref(),
            Some("dibs/rescue/worktree1-20260210T080000"),
            "a later time under the older prefix beats an earlier one under the new prefix"
        );
        assert_eq!(
            newest(&[
                "dibs/rescue/worktree1-20260210T080000",
                "yw/rescue/worktree1-20260210T080000",
            ])
            .as_deref(),
            Some("yw/rescue/worktree1-20260210T080000"),
            "on equal times the new prefix wins"
        );
        assert_eq!(newest(&[]), None);
    }

    #[test]
    fn a_rescue_branch_names_the_worktree_and_the_utc_second() {
        let name = WorktreeName::parse("worktree2").unwrap();
        let at = OffsetDateTime::from_unix_timestamp(1_772_442_307)
            .unwrap()
            .to_offset(UtcOffset::from_hms(2, 0, 0).unwrap());
        assert_eq!(
            rescue_branch(&name, at),
            "yw/rescue/worktree2-20260302T090507"
        );
    }
}
