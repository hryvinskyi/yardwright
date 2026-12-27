//! The tree made ready for the work, with what comes into its branch.

use yw_run::{Run, Spent, Step, Workplace};

use super::Rounds;
use super::ends::{brought, tree_failure};

impl Rounds<'_> {
    /// Makes the tree ready for its work. What comes into the branch comes first, so that the tree is
    /// ready for what it holds then; a tree with conflicts in it is made ready before they are.
    pub(super) fn prepare(&self, place: &Workplace, run: &Run, issues: &[u64]) -> (Step, Spent) {
        let Some(bringing) = run.bringing() else {
            let (failure, spent) = self.make_ready(place, run);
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
        let (failure, spent) = self.make_ready(place, run);
        (failure.unwrap_or_else(|| brought(bring_in())), spent)
    }

    fn make_ready(&self, place: &Workplace, run: &Run) -> (Option<Step>, Spent) {
        // Work taken up again starts from what the pull request holds, and any other from the base.
        let start = if run.published().is_some() {
            self.trees.clean_head(place)
        } else {
            let base = place.base.clone();
            self.trees.require_at(place, &base).map(|()| base)
        };
        let start = match start {
            Ok(start) => start,
            Err(error) => return (Some(tree_failure(error)), Spent::default()),
        };
        self.required(
            &self.settings.prepare,
            place,
            run,
            &start,
            None,
            "preparation",
        )
    }
}
