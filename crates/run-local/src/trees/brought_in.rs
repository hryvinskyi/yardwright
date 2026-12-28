//! What a run's branch gets from beside it, as a merge: what its base got meanwhile, or what the forge
//! made of its pull request.

use std::fs;
use std::io;
use std::path::Path;

use yw_domain::commit::CommitSha;
use yw_run::{Bringing, Conflict, Workplace, commit_message};

use super::{TreeError, Trees, git, run};

/// How this machine settled the same conflict before is no part of a run: its agent settles it, and
/// the checks and the review see how.
const NO_MEMORY: [&str; 2] = ["-c", "rerere.enabled=false"];

/// The commit whose merge yw began in a tree, for as long as that is under way. It tells that merge
/// from one an agent began as part of its work.
const OWN_MERGE: &str = "refs/worktree/yw/merge";

impl Trees {
    /// Merges what `bringing` names into the branch of `place`, with a commit that refers to `issues`.
    /// Answers the files that conflict, with the merge left under way in the tree, and none when the
    /// branch holds it.
    ///
    /// # Errors
    /// The tree has changes nobody committed or is on another branch, or git does not begin the
    /// merge; the tree is as it was then.
    pub(crate) fn bring_in(
        &self,
        place: &Workplace,
        bringing: &Bringing,
        issues: &[u64],
    ) -> Result<Vec<Conflict>, TreeError> {
        let head = self.clean_head(place)?;
        let (tree, commit) = (&place.tree, &bringing.commit);
        let held = [
            "merge-base",
            "--is-ancestor",
            commit.as_str(),
            head.as_str(),
        ];
        if run(tree, held)?.status.success() {
            return Ok(Vec::new());
        }
        git(tree, ["update-ref", OWN_MERGE, commit.as_str()])?;
        let merge = [
            "merge",
            "--quiet",
            "--no-ff",
            "--no-commit",
            commit.as_str(),
        ];
        let merged = run(tree, NO_MEMORY.into_iter().chain(merge))?;
        if merged.status.success() {
            self.end_merge(place, bringing, issues)?;
            return Ok(Vec::new());
        }
        let conflicts = git(tree, ["diff", "--name-only", "--diff-filter=U", "-z"])?
            .split('\0')
            .filter(|file| !file.is_empty())
            .map(|file| {
                let left_as = if is_marked(tree, file, commit)? {
                    None
                } else {
                    Some(standing_at(tree, file)?)
                };
                Ok(Conflict {
                    file: file.to_owned(),
                    left_as,
                })
            })
            .collect::<Result<Vec<_>, TreeError>>()?;
        if conflicts.is_empty() {
            self.undo_merge(place)?;
            return Err(TreeError::Refused {
                command: "merge".to_owned(),
                said: String::from_utf8_lossy(&merged.stderr).trim().to_owned(),
            });
        }
        Ok(conflicts)
    }

    /// Ends the merge of `bringing` that is under way in the tree, once each of its conflicts is
    /// settled: no mark of it is left in the file, or, where there was none, the file was touched or
    /// the agent `spoke_of` it. Answers those that are not, and leaves the merge under way for them.
    ///
    /// # Errors
    /// Another merge or none is under way, or git cannot commit it.
    pub(crate) fn settle(
        &self,
        place: &Workplace,
        bringing: &Bringing,
        issues: &[u64],
        spoke_of: impl Fn(&str) -> bool,
    ) -> Result<Vec<Conflict>, TreeError> {
        self.require_branch(place)?;
        let tree = &place.tree;
        if named(tree, "MERGE_HEAD")?.as_ref() != Some(&bringing.commit) {
            return Err(TreeError::WorkChanged(
                "the merge the agent had to settle is not under way any more",
            ));
        }
        let mut left = Vec::new();
        for conflict in &bringing.conflicts {
            let file = conflict.file.as_str();
            let is_open = match &conflict.left_as {
                None => is_marked(tree, file, &bringing.commit)?,
                Some(as_it_was) => {
                    !spoke_of(file)
                        && standing_at(tree, file)? == *as_it_was
                        && is_unmerged(tree, file)?
                }
            };
            if is_open {
                left.push(conflict.clone());
            }
        }
        if left.is_empty() {
            self.end_merge(place, bringing, issues)?;
        }
        Ok(left)
    }

    /// Takes the tree back to its commit when a merge that yw began is under way in it. One that the
    /// agent began is part of its work and stays.
    ///
    /// # Errors
    /// The tree is on another branch, or git refuses.
    pub(crate) fn undo_merge(&self, place: &Workplace) -> Result<(), TreeError> {
        let head = self.head(place)?;
        let own = named(&place.tree, OWN_MERGE)?;
        if own.is_none() {
            return Ok(());
        }
        if named(&place.tree, "MERGE_HEAD")? == own {
            self.restore(&place.tree, &head)?;
        }
        forget_own_merge(&place.tree)
    }

    fn end_merge(
        &self,
        place: &Workplace,
        bringing: &Bringing,
        issues: &[u64],
    ) -> Result<(), TreeError> {
        let message = commit_message(&bringing.subject(&place.branch), issues);
        self.stage(&place.tree)?;
        git(&place.tree, ["commit", "--quiet", "--message", &message])?;
        forget_own_merge(&place.tree)
    }
}

fn forget_own_merge(tree: &Path) -> Result<(), TreeError> {
    git(tree, ["update-ref", "-d", OWN_MERGE]).map(drop)
}

/// The commit that `reference` names in `tree`; none when there is no such name.
pub(super) fn named(tree: &Path, reference: &str) -> Result<Option<CommitSha>, TreeError> {
    let found = run(tree, ["rev-parse", "--verify", "--quiet", reference])?;
    if !found.status.success() {
        return Ok(None);
    }
    let commit = String::from_utf8_lossy(&found.stdout);
    Ok(Some(CommitSha::parse(commit.trim())?))
}

/// Whether git still holds the sides of `file` apart.
fn is_unmerged(tree: &Path, file: &str) -> Result<bool, TreeError> {
    let sides = ["--literal-pathspecs", "ls-files", "--unmerged", "--", file];
    Ok(!git(tree, sides)?.is_empty())
}

/// What stands at `file` of `tree`, by which a file nobody touched is known again.
fn standing_at(tree: &Path, file: &str) -> Result<String, TreeError> {
    let path = tree.join(file);
    let found = match fs::symlink_metadata(&path) {
        Ok(found) => found,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok("nothing".to_owned()),
        Err(error) => return Err(error.into()),
    };
    Ok(if found.is_file() {
        git(tree, ["hash-object", "--no-filters", "--", file])?
    } else if found.is_symlink() {
        format!("link to {}", fs::read_link(&path)?.display())
    } else {
        "directory".to_owned()
    })
}

/// Whether `file` of `tree` still has a mark that git left in it for the merge of `commit`. A mark is
/// as long as the file's attributes say, so it is known by its words: the last one names the commit,
/// and the first is counted against those both sides hold of their own, since a project may keep a
/// file with marks to test with.
fn is_marked(tree: &Path, file: &str, commit: &CommitSha) -> Result<bool, TreeError> {
    let path = tree.join(file);
    match fs::symlink_metadata(&path) {
        Ok(found) if found.is_file() => {}
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    }
    let held = fs::read(&path)?;
    if marks(&held, b'>', commit.as_str()) > 0 {
        return Ok(true);
    }
    let of_side = |side: &str| -> Result<usize, TreeError> {
        let shown = run(tree, ["cat-file", "blob", &format!("{side}:{file}")])?;
        // A side without the file has no marks in it.
        Ok(marks(&shown.stdout, b'<', "HEAD"))
    };
    let begun = marks(&held, b'<', "HEAD");
    Ok(begun > 0 && begun > of_side("HEAD")?.max(of_side(commit.as_str())?))
}

/// How many lines of `text` begin with a run of `mark`, a space and `word`.
fn marks(text: &[u8], mark: u8, word: &str) -> usize {
    text.split(|byte| *byte == b'\n')
        .filter(|line| {
            let run = line.iter().take_while(|byte| **byte == mark).count();
            run > 0
                && line
                    .get(run..)
                    .and_then(|rest| rest.strip_prefix(b" "))
                    .is_some_and(|rest| rest.starts_with(word.as_bytes()))
        })
        .count()
}
