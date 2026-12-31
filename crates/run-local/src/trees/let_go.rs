//! The branch that a run left on this machine, deleted without losing a commit that nobody agreed to
//! lose.

use std::path::{Path, PathBuf};

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::run::deletion::LostCommit;
use yw_domain::run::foreign_line::ForeignLine;

use super::brought_back::branch_at;
use super::git::git;
use super::started::is_same_place;
use super::{TreeError, Trees};

/// The commits that one branch of the checkout holds and no other branch, no branch of a remote as that
/// was last fetched, and no tag.
#[derive(Debug, PartialEq, Eq)]
pub struct OnlyHere {
    /// The commit the branch is at.
    pub tip: CommitSha,
    /// The commits, the latest first: [`LostCommit::MAX_NAMED`] at most.
    pub commits: Vec<LostCommit>,
    /// How many more there are.
    pub more: u32,
}

impl OnlyHere {
    /// Whether they may be lost, for somebody who `agreed` to that when the branch was at the commit
    /// they name.
    pub fn may_go(&self, agreed: Option<&CommitSha>) -> bool {
        agreed == Some(&self.tip)
    }
}

/// What became of a branch that was to be deleted.
#[derive(Debug, PartialEq, Eq)]
pub enum LetGo {
    /// It is gone, also when it was before.
    Gone,
    /// It is where it was, since these commits would be gone with it.
    Stays(OnlyHere),
}

impl Trees {
    /// The commits that would be lost with `branch`; none when each of them is elsewhere too, or there is
    /// no such branch.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn only_in(&self, branch: &BranchName) -> Result<Option<OnlyHere>, TreeError> {
        match branch_at(self.checkout(), branch)? {
            Some(tip) => self.only_at(branch, tip),
            None => Ok(None),
        }
    }

    /// Where `branch` is checked out beside the `trees` that go with it.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn open_elsewhere(
        &self,
        branch: &BranchName,
        trees: &[&Path],
    ) -> Result<Option<PathBuf>, TreeError> {
        let goes = |open: &PathBuf| trees.iter().any(|tree| is_same_place(open, tree));
        let mut open = self.all_open_in(branch)?.into_iter();
        Ok(open.find(|open| !goes(open)))
    }

    /// Deletes `branch` from the checkout, and nowhere else. Where commits would be lost with it, that
    /// takes somebody who `agreed` to it and named the commit the branch is at.
    ///
    /// # Errors
    /// [`TreeError::OpenElsewhere`] when a worktree has the branch checked out, or [`TreeError`] when git
    /// does not delete it. The branch is where it was then.
    pub fn let_go(
        &self,
        branch: &BranchName,
        agreed: Option<&CommitSha>,
    ) -> Result<LetGo, TreeError> {
        let reference = format!("refs/heads/{branch}");
        while let Some(tip) = branch_at(self.checkout(), branch)? {
            if let Some(tree) = self.open_in(branch)? {
                let branch = branch.clone();
                return Err(TreeError::OpenElsewhere { branch, tree });
            }
            let only = self.only_at(branch, tip.clone())?;
            if let Some(only) = only.filter(|only| !only.may_go(agreed)) {
                return Ok(LetGo::Stays(only));
            }
            // Git deletes it only where it still is at the commit that was looked at. A branch may stand
            // for another one, which is not to go in its place.
            let delete = ["update-ref", "--no-deref", "-d", &reference, tip.as_str()];
            if let Err(error) = git(self.checkout(), delete)
                && branch_at(self.checkout(), branch)? == Some(tip)
            {
                return Err(error);
            }
        }
        Ok(LetGo::Gone)
    }

    /// The commits that would be lost with `branch` while that is at `tip`.
    fn only_at(&self, branch: &BranchName, tip: CommitSha) -> Result<Option<OnlyHere>, TreeError> {
        let itself = format!("--exclude={branch}");
        let not_elsewhere = [
            tip.as_str(),
            "--not",
            &itself,
            "--branches",
            "--remotes",
            "--tags",
        ];
        let asked = |ask: &[&str]| git(self.checkout(), ask.iter().chain(&not_elsewhere));
        let count = asked(&["rev-list", "--count"])?;
        let count: usize = count
            .parse()
            .map_err(|_| TreeError::Unreadable("how many commits a branch holds"))?;
        if count == 0 {
            return Ok(None);
        }
        let most = format!("--max-count={}", LostCommit::MAX_NAMED);
        let list = ["log", "-z", "--no-show-signature", "--encoding=UTF-8"];
        let named = asked(&[&list[..], &["--format=%H %s", &most]].concat())?;
        let commits = named
            .split('\0')
            .filter_map(|commit| commit.split_once(' '))
            .map(|(commit, title)| {
                let commit = CommitSha::parse(commit)?;
                let title = ForeignLine::of(title);
                Ok(LostCommit { commit, title })
            })
            .collect::<Result<Vec<_>, TreeError>>()?;
        let more = count.saturating_sub(commits.len());
        Ok(Some(OnlyHere {
            tip,
            commits,
            more: u32::try_from(more).unwrap_or(u32::MAX),
        }))
    }
}
