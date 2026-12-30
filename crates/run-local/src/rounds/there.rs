//! What an agent is told of the pull request that its run goes on in.

use yw_run::{Given, PullBrief, WorkThere, Workplace};

use super::Rounds;
use crate::trees::TreeError;

/// What the pull request said that a run goes on in, when the run began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PullSaid<'a> {
    /// Its title.
    pub title: &'a str,
    /// Its text.
    pub text: &'a str,
}

impl<'a> Rounds<'a> {
    /// What that pull request changed when the run began, against the base it had then; none for a run
    /// that goes on in no pull request.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub(super) fn change_there(&self, place: &Workplace) -> Result<Option<String>, TreeError> {
        let (Some(_), Some(from)) = (self.goes_on_in, &place.from) else {
            return Ok(None);
        };
        let base = self.trees.base_in(from, place.base.as_str())?;
        self.trees.diff(&place.tree, &base, from).map(Some)
    }

    /// The work that the branch held before that of the run, as `given` knows of it, with what its pull
    /// request says and its `change`.
    pub(super) fn work_there<'b>(
        &self,
        given: &Given<'b>,
        change: Option<&'b str>,
    ) -> Option<WorkThere<'b>>
    where
        'a: 'b,
    {
        let there = given.work_there?;
        let pull = self.goes_on_in.zip(change).map(|(said, diff)| PullBrief {
            title: said.title,
            text: said.text,
            diff,
        });
        Some(WorkThere {
            pull: pull.or(there.pull),
        })
    }
}
