//! The tree made ready for the work, with what comes into its branch.

use std::time::Instant;

use yw_run::{Limit, Run, Spent, Step, Workplace};

use super::ends::{broken, brought, elapsed, limit, time_left, tree_failure};
use super::{Progress, Rounds};
use crate::trees::{CopyError, Unfit};

impl Rounds<'_> {
    /// Makes the tree ready for its work. What comes into the branch comes first, so that the tree is
    /// ready for what it holds then; a tree with conflicts in it is made ready before they are.
    pub(super) fn prepare(
        &self,
        place: &Workplace,
        progress: &Progress,
        issues: &[u64],
    ) -> (Step, Spent) {
        // What an earlier copying that was cut off left would count as work nobody committed.
        if !self.settings.copy.is_empty()
            && let Err(error) = self.trees.clear_unfinished_copy(&place.tree)
        {
            return (tree_failure(error), Spent::default());
        }
        let Some(bringing) = progress.run.bringing() else {
            let (failure, spent) = self.make_ready(place, progress);
            return (
                failure.unwrap_or_else(|| Step::Prepared(place.clone())),
                spent,
            );
        };
        let bring_in = || {
            self.trees.undo_merge(place)?;
            self.trees.bring_in(place, bringing, issues)
        };
        let conflicts = match bring_in() {
            Ok(conflicts) => !conflicts.is_empty(),
            Err(error) => return (tree_failure(error), Spent::default()),
        };
        if conflicts && let Err(error) = self.trees.undo_merge(place) {
            return (tree_failure(error), Spent::default());
        }
        let (failure, spent) = self.make_ready(place, progress);
        (failure.unwrap_or_else(|| brought(bring_in())), spent)
    }

    fn make_ready(&self, place: &Workplace, progress: &Progress) -> (Option<Step>, Spent) {
        let run = &progress.run;
        // Work taken up again starts from what the pull request holds, work that went back from where that
        // left it, and any other from where its tree was made.
        let start = if run.published().is_some() {
            self.trees.clean_head(place)
        } else {
            let landed = progress.landed.as_ref();
            let start = landed.map_or(place.start(), |landed| &landed.commit);
            self.trees.require_at(place, start).map(|()| start.clone())
        };
        let start = match start {
            Ok(start) => start,
            Err(error) => return (Some(tree_failure(error)), Spent::default()),
        };
        let copying = Instant::now();
        let copied = self.copy_files(place, run);
        let copying = Spent::time(elapsed(copying.elapsed()));
        if copied.is_some() {
            return (copied, copying);
        }
        let (failure, spent) = self.required(
            &self.settings.prepare,
            place,
            run,
            &start,
            None,
            "preparation",
        );
        (failure, copying.plus(spent))
    }

    /// Why the tree did not get the files that git does not keep; none when it has them.
    fn copy_files(&self, place: &Workplace, run: &Run) -> Option<Step> {
        let time = self.trees.time_left(time_left(run));
        let copy = &self.settings.copy;
        let copied = self
            .trees
            .copy_into(&place.tree, copy, Unfit::StopsAll, time, self.stop);
        copied.err().map(|error| match error {
            CopyError::Stopped => Step::Stopped,
            CopyError::OutOfTime => limit(Limit::Time),
            CopyError::Refused(_)
            | CopyError::Many(_)
            | CopyError::Large(_)
            | CopyError::Unanswered
            | CopyError::Unnoted(_) => broken(error.to_string()),
        })
    }
}
