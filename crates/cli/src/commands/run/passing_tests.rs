//! When the claim that a run took on is its member's again.

use time::OffsetDateTime;
use yw_run::Step;

use super::super::super::journal::record::ClaimStands::{Asked, Back, GoesBack, Taken};
use super::super::super::journal::record::tests::{attempt, found};
use super::super::super::journal::record::{Record, TakenOn};
use super::super::super::sample::{begun_in_a_pull, record, with_settings};
use super::super::claims::managed_owner;
use super::*;

/// The run that began in a pull request and waits, once its member's claim on the item `stands` so.
fn with_a_claim(stands: ClaimStands) -> Record {
    let at = OffsetDateTime::UNIX_EPOCH;
    let mut record = begun_in_a_pull();
    record.taken_on = Some(TakenOn {
        claimed_at: at,
        renewed_at: at,
        pull: "acme/widgets#7".parse().unwrap(),
        stands,
    });
    record
}

/// Also once its request went out and no answer came, as the server may have granted it.
#[test]
fn a_run_owes_its_member_the_claim_from_the_request_for_it_until_it_published_or_gave_it_back() {
    for (stands, owes) in [
        (Asked, true),
        (Taken, true),
        (GoesBack, true),
        (Back, false),
    ] {
        assert_eq!(owes_it_back(&with_a_claim(stands)), owes, "{stands:?}");
    }
    assert!(!owes_it_back(&begun_in_a_pull()), "it took none on");

    let mut published = with_a_claim(Taken);
    published.publication = Some(attempt("Bills were a cent off.", found()));
    assert!(!owes_it_back(&published), "the pull request has its work");

    let mut at_work = with_a_claim(Taken);
    at_work.progress.run = record(vec![], true).progress.run;
    assert!(!owes_it_back(&at_work), "it goes on");
    let run = &at_work.progress.run;
    at_work.progress.run = run.after(Step::Stopped, Default::default()).unwrap();
    assert!(owes_it_back(&at_work), "it is over");
}

/// Whoever asks for the claim by the name of the run is refused once it is the member's.
#[test]
fn a_claim_that_went_back_is_the_members_and_no_more_the_runs() {
    for (stands, owner) in [
        (ClaimStands::Taken, Some("r-0123456789ab")),
        (ClaimStands::Back, None),
    ] {
        let record = with_settings(with_a_claim(stands), "[run]\nworktree = 'pool'");
        assert_eq!(managed_owner(&record, record.item()), owner);
    }
}

/// The server refuses both where the claim stands so already, and nothing is left to give back.
#[test]
fn a_claim_that_somebody_else_has_by_now_or_that_is_gone_is_owed_no_more() {
    for (code, is_settled) in [("no_claim", true), ("not_holder", true), ("network", false)] {
        assert_eq!(settles_it(code), is_settled, "{code}");
    }
}
