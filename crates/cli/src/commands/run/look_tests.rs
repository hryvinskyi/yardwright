//! What a review that a person asked for leaves of the record of their run.

use yw_run::{Decision, Failure, Review, Step};

use super::*;
use crate::commands::run::journal::record::tests::{attempt, found};
use crate::commands::run::journal::record::{CiOutcome, KeptWork};
use crate::commands::run::sample::{asked_to_look, place, published};

/// Whether the pull request was told of, where the work and the pull request stand and who works for the
/// run: whatever a review comes to, it changes none of it, and nobody is told of the same twice.
#[test]
fn a_run_stands_after_a_review_on_request_as_it_stood_before_it_whatever_the_end() {
    let commit = |digit: &str| CommitSha::parse(&digit.repeat(40)).unwrap();
    let mut before = published(CiOutcome::Refused, true);
    before.told = true;
    before.shown = Some(commit("c"));
    before.standing = Some(attempt("Bills were a cent off.", found()));
    before.kept = Some(KeptWork {
        head: commit("e"),
        on: commit("d"),
        owed: true,
        goes_along: false,
    });
    let approved = Review::new(Decision::Approve, Vec::new()).unwrap();
    for end in [
        Step::Reviewed(approved),
        Step::Failed(Failure::AgentFailed),
        Step::Stopped,
    ] {
        let mut record = asked_to_look(before.clone(), vec![Step::Prepared(place()), end]);
        assert_eq!(record.publication, None, "a stop can end it");
        assert_eq!(record.shown, Some(commit("d")), "the reviewer is told");
        // Whatever ends a run writes down that nobody was told of it yet.
        record.told = false;
        record.end_look();
        let as_before = Record {
            progress: record.progress.clone(),
            ..before.clone()
        };
        assert_eq!(record, as_before);
    }
}
