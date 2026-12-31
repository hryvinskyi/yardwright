//! The work of a run put on top of its base as that is now.

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_run::{Bringing, PublicationTarget, Workplace};

use super::git::{git, has_commit, run};
use super::{TreeError, Trees};

impl Trees {
    /// Puts the work of `tree` on top of `base` as it is now, or brings that into work which holds a
    /// merge or began from commits of others. Answers the commit it went onto when that moved the work,
    /// and none when the work was on top of it already. On a conflict the tree is left as it was before.
    ///
    /// # Errors
    /// [`TreeError::Conflict`] naming the files, or [`TreeError`] when git cannot do it.
    pub(crate) fn rebase(
        &self,
        place: &Workplace,
        head: &CommitSha,
        base: &str,
    ) -> Result<Option<CommitSha>, TreeError> {
        self.refresh(base)?;
        let onto = CommitSha::parse(&git(
            &place.tree,
            ["rev-parse", "--verify", &format!("{base}^{{commit}}")],
        )?)?;
        self.rebase_onto(place, head, onto, &[])
    }

    /// Does the same with `base` as the remote has it now, for a push to the `target`. A commit
    /// made for that refers to `issues`.
    ///
    /// # Errors
    /// [`TreeError::Conflict`] naming the files, or [`TreeError`] when git cannot do it.
    pub(crate) fn rebase_for_push(
        &self,
        place: &Workplace,
        head: &CommitSha,
        base: &str,
        target: Option<&PublicationTarget>,
        issues: &[u64],
    ) -> Result<Option<CommitSha>, TreeError> {
        let branch = BranchName::parse(self.forge_branch(base)?)?;
        let destination = match target {
            Some(target) => self.checked_destination(base, target)?,
            None => self.push_destination(base)?,
        };
        let onto = self
            .remote_ref(&destination, &branch)?
            .ok_or(TreeError::WorkChanged(
                "the remote base branch is unavailable",
            ))?;
        if onto != place.base && !has_commit(&place.tree, &onto)? {
            if let Some(target) = target {
                Self::require_read_destination(&place.tree, &destination, target)?;
            }
            self.fetch(&place.tree, &destination, onto.as_str())?;
        }
        self.rebase_onto(place, head, onto, issues)
    }

    fn rebase_onto(
        &self,
        place: &Workplace,
        head: &CommitSha,
        onto: CommitSha,
        issues: &[u64],
    ) -> Result<Option<CommitSha>, TreeError> {
        self.require_at(place, head)?;
        let tree = &place.tree;
        if onto == place.base {
            return Ok(None);
        }
        if git(tree, ["merge-base", place.base.as_str(), onto.as_str()])? != place.base.as_str() {
            return Err(TreeError::WorkChanged(
                "the remote base no longer descends from the recorded base",
            ));
        }
        if git(tree, ["merge-base", head.as_str(), onto.as_str()])? == onto.as_str() {
            return Ok(Some(onto));
        }
        // A rebase writes the commits of others anew with those of the run, and leaves a merge out, and
        // what was settled in it with it.
        let its_own = format!("{onto}..{head}");
        let merges = ["rev-list", "--merges", "--max-count=1", &its_own];
        if place.from.is_some() || !git(tree, merges)?.is_empty() {
            let conflicts = self.bring_in(place, &Bringing::of_base(onto.clone()), issues)?;
            if conflicts.is_empty() {
                return Ok(Some(onto));
            }
            self.undo_merge(place)?;
            let files = conflicts.into_iter().map(|conflict| conflict.file);
            return Err(TreeError::Conflict(files.collect()));
        }
        let rebased = run(tree, ["rebase", "--quiet", onto.as_str()])?;
        if !rebased.status.success() {
            let files = git(tree, ["diff", "--name-only", "--diff-filter=U"])?;
            git(tree, ["rebase", "--abort"])?;
            return Err(TreeError::Conflict(
                files.lines().map(str::to_owned).collect(),
            ));
        }
        Ok(Some(onto))
    }
}
