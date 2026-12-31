//! Commits joined onto one another without a tree: what several changes make together, and where in the
//! history each of them stands.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Stdio;

use yw_domain::commit::CommitSha;

use super::apart::Apart;
use super::git::{answered, git, has_commit, run};
use super::remade_merges::{Made, merging_as_the_forge_does};
use super::{TreeError, Trees};

/// Who made every commit that joins two others, and what it says. All of it is the same on every machine,
/// so that the same commits always make the same one.
const MADE_BY: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "yw"),
    ("GIT_AUTHOR_EMAIL", "yw@localhost"),
    ("GIT_COMMITTER_NAME", "yw"),
    ("GIT_COMMITTER_EMAIL", "yw@localhost"),
];

/// Joins commits.
pub struct Assembly<'t> {
    trees: &'t Trees,
    apart: Apart,
}

/// What became of a commit that was joined onto another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Assembled {
    /// This commit holds both.
    At(CommitSha),
    /// They disagree on these files.
    Conflict(Vec<String>),
}

impl Trees {
    /// What joins commits of the checkout.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn assembly(&self) -> Result<Assembly<'_>, TreeError> {
        Ok(Assembly {
            trees: self,
            apart: self.apart()?,
        })
    }

    /// The commit that `name` stands for, as git understands it; none when it stands for nothing. The
    /// branch of a remote is brought up to date first.
    ///
    /// # Errors
    /// [`TreeError`] when the remote does not answer or git could not be run.
    pub fn commit_named(&self, name: &str) -> Result<Option<CommitSha>, TreeError> {
        self.refresh(name)?;
        let commit = format!("{name}^{{commit}}");
        let look = [
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &commit,
        ];
        let found = run(self.checkout(), look)?;
        if !found.status.success() {
            return Ok(None);
        }
        let found = String::from_utf8_lossy(&found.stdout);
        Ok(Some(CommitSha::parse(found.trim_end())?))
    }

    /// Whether the checkout has `commit`, once it was asked for at the remote where work against `base`
    /// goes. No ref changes for that.
    ///
    /// # Errors
    /// [`TreeError`] when git could not be run, or the time was up.
    pub fn obtain(&self, commit: &CommitSha, base: &str) -> Result<bool, TreeError> {
        if has_commit(self.checkout(), commit)? {
            return Ok(true);
        }
        match self.fetch(self.checkout(), &self.remote_of(base)?, commit.as_str()) {
            Ok(()) => Ok(has_commit(self.checkout(), commit)?),
            Err(TreeError::Refused { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// The nearest tag that matches `pattern` and that all of `commits` come after, with its commit.
    ///
    /// # Errors
    /// [`TreeError`] when git could not be run.
    pub fn tag_before(
        &self,
        commits: &[CommitSha],
        pattern: &str,
    ) -> Result<Option<(String, CommitSha)>, TreeError> {
        let shared = ["merge-base", "--octopus"].into_iter();
        let shared = shared.chain(commits.iter().map(CommitSha::as_str));
        let shared = run(self.checkout(), shared)?;
        if !shared.status.success() {
            return Ok(None);
        }
        let shared = String::from_utf8_lossy(&shared.stdout);
        let look = ["describe", "--tags", "--abbrev=0", "--match", pattern];
        let found = run(self.checkout(), look.into_iter().chain([shared.trim_end()]))?;
        if !found.status.success() {
            return Ok(None);
        }
        let tag = String::from_utf8_lossy(&found.stdout).trim_end().to_owned();
        let at = self.commit_named(&format!("refs/tags/{tag}"))?;
        Ok(at.map(|at| (tag, at)))
    }

    /// Whether the two commits have one in common that both come after. In a shallow clone it may not be
    /// known.
    ///
    /// # Errors
    /// [`TreeError`] when git could not be run.
    pub fn are_related(&self, one: &CommitSha, other: &CommitSha) -> Result<bool, TreeError> {
        let look = ["merge-base", one.as_str(), other.as_str()];
        Ok(run(self.checkout(), look)?.status.success())
    }

    /// `commit` and all before it that `base` does not hold; nothing when `base` holds it.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn beyond(
        &self,
        base: &CommitSha,
        commit: &CommitSha,
    ) -> Result<BTreeSet<CommitSha>, TreeError> {
        let without = format!("^{base}");
        let listed = git(self.checkout(), ["rev-list", commit.as_str(), &without])?;
        let commits = listed.lines().map(CommitSha::parse);
        Ok(commits.collect::<Result<_, _>>()?)
    }

    /// The first line of what the author of `commit` wrote.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn subject_of(&self, commit: &CommitSha) -> Result<String, TreeError> {
        let look = ["show", "--no-patch", "--no-show-signature", "--format=%s"];
        git(self.checkout(), look.into_iter().chain([commit.as_str()]))
    }

    /// Whether `tree` still holds the commit `at` as it is, whatever was added to it.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn still_holds(&self, tree: &Path, at: &CommitSha) -> Result<bool, TreeError> {
        let status = [
            "status",
            "--porcelain",
            "--untracked-files=no",
            "--ignore-submodules=untracked",
        ];
        let head = git(tree, ["rev-parse", "HEAD"])?;
        Ok(head == at.as_str() && git(tree, status)?.is_empty())
    }

    /// Takes `tree`, which was opened for the commands of the project, to the commit `at`. Whatever they changed
    /// or added is gone, but for what git ignores. A branch that one of them checked out there stays where it is.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn turn_to(&self, tree: &Path, at: &CommitSha) -> Result<(), TreeError> {
        self.registered(tree)?;
        git(
            tree,
            ["checkout", "--quiet", "--force", "--detach", at.as_str()],
        )?;
        git(tree, ["clean", "--quiet", "--force", "-d"]).map(drop)
    }

    /// Clears away `tree`, where whoever opened it ended before that. One that git does not know is not
    /// touched.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn clear_opened(&self, tree: &Path) -> Result<(), TreeError> {
        let place = |tree: &Path| Some(tree.parent()?.canonicalize().ok()?.join(tree.file_name()?));
        let Some(wanted) = place(tree) else {
            return Ok(());
        };
        let known = self.worktrees()?;
        if known.iter().any(|one| place(one).as_ref() == Some(&wanted)) {
            self.discard(tree)?;
        }
        Ok(())
    }

    /// Keeps `commit` by the ref `name`, so that git does not clear it away.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn hold(&self, name: &str, commit: &CommitSha) -> Result<(), TreeError> {
        git(self.checkout(), ["update-ref", name, commit.as_str()]).map(drop)
    }

    /// Takes away every ref under `folder`, which ends with a slash.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn let_go_under(&self, folder: &str) -> Result<(), TreeError> {
        for name in self.kept_under(folder)? {
            git(
                self.checkout(),
                ["update-ref", "-d", &format!("{folder}{name}")],
            )?;
        }
        Ok(())
    }
}

impl Assembly<'_> {
    /// Joins `brought` onto `onto`. Where the one holds the other already, that is the one that holds
    /// both. Neither the attributes of the project nor the ways of this machine to merge have a say.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot, or the time was up.
    pub fn join(&self, onto: &CommitSha, brought: &CommitSha) -> Result<Assembled, TreeError> {
        if self.holds(onto, brought)? {
            return Ok(Assembled::At(onto.clone()));
        }
        if self.holds(brought, onto)? {
            return Ok(Assembled::At(brought.clone()));
        }
        let options = ["--name-only", "-z"];
        let merge = merging_as_the_forge_does(&self.apart, &options, onto, brought);
        let merged = self.trees.within_budget(merge, "merge-tree")?;
        match Made::of(&merged)? {
            Made::Whole(tree) => self.commit(tree, onto, brought).map(Assembled::At),
            Made::Conflicting(files) => {
                let files = files
                    .split(|byte| *byte == 0)
                    .filter(|file| !file.is_empty());
                let files = files.map(|file| String::from_utf8_lossy(file).into_owned());
                Ok(Assembled::Conflict(files.collect()))
            }
        }
    }

    /// Whether `commit` is `head` or one of those before it.
    fn holds(&self, head: &CommitSha, commit: &CommitSha) -> Result<bool, TreeError> {
        let look = [
            "merge-base",
            "--is-ancestor",
            commit.as_str(),
            head.as_str(),
        ];
        let mut command = self.apart.command();
        Ok(command
            .args(look)
            .stdin(Stdio::null())
            .output()?
            .status
            .success())
    }

    /// The commit with `tree` that comes after both, dated as the later of them.
    fn commit(
        &self,
        tree: &str,
        onto: &CommitSha,
        brought: &CommitSha,
    ) -> Result<CommitSha, TreeError> {
        let dates = ["show", "--no-patch", "--no-show-signature", "--format=%ct"];
        let mut command = self.apart.command();
        command.args(dates).args([onto.as_str(), brought.as_str()]);
        let dates = answered("show", command.stdin(Stdio::null()).output()?)?;
        let dates = String::from_utf8_lossy(&dates);
        let latest = dates
            .lines()
            .filter_map(|date| date.parse::<u64>().ok())
            .max();
        let date = latest.ok_or(TreeError::Unreadable("when the commits were made"))?;
        let date = format!("@{date} +0000");
        let mut command = self.apart.command();
        command
            .envs(MADE_BY)
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .args(["-c", "i18n.commitEncoding=UTF-8"])
            .args([
                "commit-tree",
                tree,
                "-p",
                onto.as_str(),
                "-p",
                brought.as_str(),
            ])
            .args(["-m", &format!("Join {brought}")])
            .stdin(Stdio::null());
        let made = answered("commit-tree", command.output()?)?;
        Ok(CommitSha::parse(String::from_utf8_lossy(&made).trim_end())?)
    }
}
