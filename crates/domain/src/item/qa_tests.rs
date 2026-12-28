//! The outcome of a check: what is said, what the item keeps of it, and when it stops speaking of the
//! work as it stands.

use super::*;
use crate::event::{EventKind, QaTold};
use crate::ids::ItemId;
use crate::item::aggregate_tests::{item, item_at};
use crate::item::{ChangeReason, Hold, HoldKind, Item, ItemStatus, NeedsPerson, Stage};
use crate::testing::{ALICE, BOB, at};

const HOLD: HoldId = HoldId(71);
const NEXT_HOLD: HoldId = HoldId(72);

fn sha(text: &str) -> CommitSha {
    CommitSha::parse(text).unwrap()
}

fn text(words: &str) -> HoldText {
    HoldText::parse(words).unwrap()
}

fn report(result: QaResult, needs_person: Option<&str>) -> QaReport {
    QaReport {
        result,
        commit: Some(sha("3f2a91c")),
        summary: QaSummary::parse("The totals of 12 invoices were compared.").unwrap(),
        needs_person: needs_person.map(text),
    }
}

/// The question a blocked check leaves to a person.
const WHY: Option<&str> = Some("Which address should the invoice show?");

/// Tells `said` of `item` as bob and answers the one event there may be.
fn tell(item: &mut Item, said: QaReport, hold: HoldId) -> Option<QaTold> {
    let mut events = item.tell_qa(said, hold, BOB, at(9)).unwrap().into_iter();
    let told = events.next().map(|event| match event {
        EventKind::QaTold(told) => told,
        other => panic!("not an outcome: {other:?}"),
    });
    assert_eq!(events.next(), None);
    told
}

fn holds(item: &Item) -> Vec<HoldId> {
    item.state().holds.iter().map(|hold| hold.id).collect()
}

#[test]
fn an_outcome_is_kept_on_an_item_that_is_held_or_done_and_moves_no_stage() {
    for (status, stage) in [
        (ItemStatus::Claimed, Stage::Claimed),
        (ItemStatus::Claimed, Stage::InReview),
        (ItemStatus::Claimed, Stage::ReadyForQa),
        (ItemStatus::Done, Stage::Closed),
    ] {
        let mut subject = item_at(4, status, stage);
        let said = report(QaResult::Passed, None);
        let told = tell(&mut subject, said.clone(), HOLD).unwrap();
        assert_eq!(
            told,
            QaTold {
                item: ItemId(4),
                by: BOB,
                result: QaResult::Passed,
                commit: said.commit.clone(),
                summary: said.summary.clone(),
                needs_person: None,
                hold: None,
                lifted: None,
            }
        );
        let kept = QaOutcome {
            report: said,
            hold: None,
            by: BOB,
            at: at(9),
            went_back: false,
        };
        assert_eq!(subject.state().qa, Some(kept), "{stage:?}");
        assert_eq!(subject.state().stage, stage);
        assert_eq!(holds(&subject), []);
    }
    for status in [ItemStatus::Open, ItemStatus::Dropped] {
        let mut subject = item(4, status);
        let before = subject.clone();
        let refused = subject.tell_qa(report(QaResult::Passed, WHY), HOLD, BOB, at(9));
        assert_eq!(refused, Err(ItemError::QaNotAccepted { status }));
        assert_eq!(subject, before);
    }
}

#[test]
fn an_outcome_that_needs_a_person_holds_the_item_and_the_next_one_lifts_that_hold_and_no_other() {
    let mut subject = item_at(4, ItemStatus::Claimed, Stage::ReadyForQa);
    let own = HoldKind::NeedsPerson(NeedsPerson {});
    subject.hold(
        HoldId(60),
        own.clone(),
        text("legal signs off"),
        ALICE,
        at(1),
    );

    let told = tell(&mut subject, report(QaResult::Blocked, WHY), HOLD).unwrap();
    assert_eq!((told.hold, told.lifted), (Some(HOLD), None));
    assert_eq!(
        subject.state().holds.last(),
        Some(&Hold {
            id: HOLD,
            kind: own,
            text: text("Which address should the invoice show?"),
            set_by: BOB,
            set_at: at(9),
        })
    );

    let told = tell(&mut subject, report(QaResult::Failed, WHY), NEXT_HOLD).unwrap();
    assert_eq!((told.hold, told.lifted), (Some(NEXT_HOLD), Some(HOLD)));
    assert_eq!(holds(&subject), [HoldId(60), NEXT_HOLD]);

    let why = ChangeReason::parse("the billing address").unwrap();
    subject.lift(NEXT_HOLD, ALICE, why, at(10)).unwrap();
    let told = tell(&mut subject, report(QaResult::Passed, None), HoldId(73)).unwrap();
    assert_eq!((told.hold, told.lifted), (None, None));
    assert_eq!(holds(&subject), [HoldId(60)]);
}

/// Something that happens to the item between two tellings of one outcome.
type Meanwhile = fn(&mut Item);

#[test]
fn the_same_outcome_told_again_is_a_new_check_only_after_something_came_of_the_first() {
    let nothing: Meanwhile = |_| {};
    let lifted: Meanwhile = |item| {
        let why = ChangeReason::parse("the billing address").unwrap();
        item.lift(HOLD, ALICE, why, at(10)).unwrap();
    };
    let back: Meanwhile = |item| {
        let mut state = item.clone().into_state();
        state.qa.as_mut().unwrap().went_back = true;
        *item = Item::restore(state).unwrap();
    };
    for (needs_person, meanwhile, by, is_new) in [
        (None, nothing, BOB, false),
        (WHY, nothing, BOB, false),
        (WHY, lifted, BOB, true),
        (None, back, BOB, true),
        (WHY, back, BOB, true),
        (None, nothing, ALICE, true),
    ] {
        let mut subject = item_at(4, ItemStatus::Claimed, Stage::ReadyForQa);
        let said = report(QaResult::Blocked, needs_person);
        tell(&mut subject, said.clone(), HOLD).unwrap();
        meanwhile(&mut subject);
        let before = subject.clone();
        let events = subject.tell_qa(said, NEXT_HOLD, by, at(11)).unwrap();
        assert_eq!(
            events.len(),
            usize::from(is_new),
            "{needs_person:?} by {by:?}"
        );
        assert_eq!(subject != before, is_new);
    }
}

#[test]
fn an_outcome_speaks_of_the_work_until_it_goes_back_or_its_pull_requests_are_at_other_commits() {
    use QaStanding::{Current, OtherCommit, WentBack};
    const FULL: &str = "3f2a91c04be7d18f3f2a91c04be7d18f3f2a91c0";
    const OTHER: &str = "b0b0b0b";
    let open = |commit| (commit, None);
    let merged = |commit, at| (commit, Some(at));
    let short = Some("3f2a91c");
    // The outcome is told at 9.
    for (went_back, commit, heads, standing) in [
        (true, Some(FULL), vec![open(FULL)], WentBack),
        (true, short, vec![open(OTHER)], WentBack),
        (false, None, vec![open(OTHER)], Current),
        (false, Some(FULL), vec![], Current),
        (false, short, vec![open(OTHER), open(FULL)], Current),
        (false, Some(FULL), vec![open("3f2a91c")], Current),
        (false, short, vec![open(OTHER)], OtherCommit),
        (false, short, vec![merged(OTHER, 10)], OtherCommit),
        (false, short, vec![merged(FULL, 10)], Current),
        (false, short, vec![merged(OTHER, 9)], Current),
        (
            false,
            short,
            vec![merged(OTHER, 8), open(OTHER)],
            OtherCommit,
        ),
        (false, short, vec![merged(FULL, 8), open(OTHER)], Current),
    ] {
        let outcome = QaOutcome {
            report: QaReport {
                commit: commit.map(sha),
                ..report(QaResult::Passed, None)
            },
            hold: None,
            by: BOB,
            at: at(9),
            went_back,
        };
        let heads: Vec<PullHead> = (heads.into_iter())
            .map(|(commit, merged)| PullHead {
                commit: sha(commit),
                merged_at: merged.map(at),
            })
            .collect();
        assert_eq!(outcome.standing(&heads), standing, "{commit:?} {heads:?}");
    }
}
