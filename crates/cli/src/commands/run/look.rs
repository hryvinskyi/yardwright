//! What a run writes down of its open pull request while a reviewer looks at the work for its person.
//! Such a review changes nothing of the run, so all of it is put back once the review is over.

use std::mem;

use serde::{Deserialize, Serialize};

use yw_domain::commit::CommitSha;
use yw_run::PublicationAttempt;

use super::Record;

/// A review that the person of a run asked for, under way or over and not told to them yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    /// The program that the reviewer works in.
    pub reviewer: String,
    /// The commit that it looks at.
    pub at: CommitSha,
    /// Whether the pull request does not show that commit.
    pub unshown: bool,
    /// What [`Record::told`] was before it.
    told: bool,
    /// What [`Record::shown`] was before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shown: Option<CommitSha>,
    /// What [`Record::standing`] was before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    standing: Option<PublicationAttempt>,
}

impl Record {
    /// Sets the pull request aside for a review of the commit `at` in the program `reviewer`, while the
    /// pull request was `observed` to show that one.
    pub fn begin_look(&mut self, reviewer: &str, observed: &CommitSha, at: CommitSha) {
        let published = self.publication.take();
        let is_as_published = published
            .as_ref()
            .is_some_and(|published| published.target.head == *observed);
        let shown = (!is_as_published).then(|| observed.clone());
        self.look = Some(Look {
            reviewer: reviewer.to_owned(),
            unshown: at != *observed,
            at,
            told: self.told,
            shown: mem::replace(&mut self.shown, shown),
            standing: mem::replace(&mut self.standing, published),
        });
        self.told = false;
    }

    /// Has the pull request stand as it did before the review.
    pub fn end_look(&mut self) {
        if let Some(look) = self.look.take() {
            self.publication = mem::replace(&mut self.standing, look.standing);
            self.shown = look.shown;
            self.told = look.told;
        }
    }
}

#[cfg(test)]
#[path = "look_tests.rs"]
mod tests;
