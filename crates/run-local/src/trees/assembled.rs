//! Commits joined onto one another without a tree: what several changes make together.

use std::process::Stdio;

use yw_domain::commit::CommitSha;

use super::apart::Apart;
use super::git::answered;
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
