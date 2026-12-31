//! What its member keeps of a run, against where the run stands.

use std::collections::BTreeMap;

use super::agents::{AgentProgramName, RunAgent};
use super::marks::{MarksChange, MarksRefused, RunMarks, RunName, RunNote};
use super::sessions::{RunSession, SessionNumber};
use super::turn::{RunStands, RunTurn};
use super::*;
use crate::testing::{ALICE, at, on_the_wire};

fn standing(state: RunState, held_up: bool, round: u32) -> RunStanding {
    RunStanding {
        state,
        held_up,
        round,
        checks: None,
    }
}

/// The run once each of these reports came, numbered from 1.
fn after(reports: &[RunStanding]) -> KeptRun {
    after_reasons(reports.iter().map(|standing| (*standing, None)))
}

/// The run once each of these reports came, numbered from 1, with why it stopped or waits.
fn after_reasons(
    reports: impl IntoIterator<Item = (RunStanding, Option<&'static str>)>,
) -> KeptRun {
    let mut kept: Option<KeptRun> = None;
    for (seq, (standing, reason)) in (1..).zip(reports) {
        let item = RunItem {
            item: ItemId(42),
            claimed_at: None,
        };
        let told = RunReport {
            seq,
            standing,
            reason: reason.map(|reason| RunReason::parse(reason).unwrap()),
            items: RunItems::new(vec![item]).unwrap(),
            machine: None,
            spending: None,
            story: None,
            pipeline: None,
            sessions: None,
            began: None,
            drift: None,
        };
        let run = RunKey::parse("r-1").unwrap();
        kept = Some(KeptRun::reported(kept.as_ref(), run, ALICE, told, at(0)));
    }
    kept.unwrap()
}

const fn turn(stands: RunStands, seq: u64) -> RunTurn {
    RunTurn { stands, seq }
}

/// The sessions of a run that had `count` of them.
fn sessions(count: u32) -> RunSessions {
    let session = |number| RunSession {
        number: SessionNumber::new(number).unwrap(),
        agents: None,
        agent: RunAgent {
            program: AgentProgramName::parse("some-agent").unwrap(),
            model: None,
            effort: None,
        },
        began_at: at(0),
        context: None,
        shortened: 0,
    };
    RunSessions::new(SessionNumber::FIRST, (1..=count).map(session).collect()).unwrap()
}

/// The change that calls each session of these numbers by the name beside it, or by none.
fn naming<const N: usize>(names: [(u32, Option<&str>); N]) -> MarksChange {
    let named = names.map(|(number, name)| {
        let name = name.map(|name| RunName::parse(name).unwrap());
        (SessionNumber::new(number).unwrap(), name)
    });
    MarksChange {
        session_names: BTreeMap::from(named),
        ..MarksChange::default()
    }
}

/// The marks of a member who called the second session of their run so.
fn second_called(name: &str) -> RunMarks {
    let sessions = sessions(2);
    RunMarks::default()
        .changed(
            naming([(2, Some(name))]),
            turn(RunStands::Works, 0),
            Some(&sessions),
        )
        .unwrap()
}

#[test]
fn a_run_waits_works_or_is_over() {
    use RunStands::{Over, Waits, Works};
    for (state, going, held_up) in [
        (RunState::Preparing, Works, Waits),
        (RunState::Implementing, Works, Waits),
        (RunState::Checking, Works, Waits),
        (RunState::Rechecking, Works, Waits),
        (RunState::Reviewing, Works, Waits),
        (RunState::Publishing, Works, Waits),
        (RunState::WaitingForCi, Works, Waits),
        (RunState::WaitingForAnswer, Waits, Waits),
        (RunState::WaitingForPerson, Waits, Waits),
        (RunState::Merged, Over, Over),
        (RunState::Rejected, Over, Over),
        (RunState::Answered, Over, Over),
        (RunState::Failed, Over, Over),
        (RunState::Stopped, Over, Over),
    ] {
        assert_eq!(standing(state, false, 1).stands(), going, "{state:?}");
        assert_eq!(standing(state, true, 1).stands(), held_up, "{state:?}");
    }
}

#[test]
fn a_run_calls_its_member_with_the_report_that_waits_for_something_else_than_before() {
    let works = standing(RunState::Implementing, false, 1);
    let asks = standing(RunState::WaitingForAnswer, false, 1);
    let checked = RunStanding {
        checks: ChecksTally::new(1, 2).ok(),
        ..asks
    };
    let ready = standing(RunState::WaitingForPerson, false, 1);
    let held = standing(RunState::WaitingForPerson, true, 1);
    let merged = standing(RunState::Merged, false, 1);
    for (reports, called) in [
        (&[works][..], 0),
        (&[asks], 1),
        (&[works, asks], 2),
        (&[asks, checked], 1),
        (&[asks, ready], 2),
        (&[ready, held], 2),
        (&[asks, standing(RunState::WaitingForAnswer, false, 2)], 2),
        (&[asks, works], 1),
        (&[asks, works, asks], 3),
        (&[ready, merged, merged], 2),
    ] {
        assert_eq!(after(reports).turn().seq, called, "{reports:?}");
    }
}

#[test]
fn a_run_that_waits_for_another_reason_calls_its_member_though_no_report_came_between() {
    let held = standing(RunState::Checking, true, 1);
    let failed = standing(RunState::Failed, false, 1);
    let ready = standing(RunState::WaitingForPerson, false, 1);
    for (stood, first, called) in [
        (held, Some("the network is away"), 2),
        (held, Some("no space left"), 1),
        // A project that moved to another server leaves the reasons of its runs behind.
        (held, None, 1),
        (failed, None, 1),
        // A pull request whose work is whole waits without a reason.
        (ready, None, 2),
    ] {
        let kept = after_reasons([(stood, first), (stood, Some("no space left"))]);
        assert_eq!(kept.turn().seq, called, "{stood:?} {first:?}");
    }
}

#[test]
fn a_run_is_new_until_its_member_saw_it_wait_and_again_when_it_waits_anew() {
    use RunStands::{Over, Waits, Works};
    let seen = |seen_seq| RunMarks {
        seen_seq,
        ..RunMarks::default()
    };
    for (marks, turn, is_new) in [
        (seen(0), turn(Waits, 3), true),
        (seen(2), turn(Over, 3), true),
        (seen(3), turn(Waits, 3), false),
        (seen(0), turn(Works, 3), false),
        (seen(0), turn(Over, 0), false),
    ] {
        assert_eq!(marks.is_new(turn), is_new, "{marks:?} {turn:?}");
    }
    let marks = RunMarks::default().seen(9, turn(Waits, 3));
    assert_eq!(marks.seen_seq, 3, "no more than was there to see");
    assert_eq!(marks.seen(1, turn(Waits, 3)).seen_seq, 3);
}

#[test]
fn a_run_that_is_over_is_put_away_until_it_goes_on() {
    use RunStands::{Over, Waits, Works};
    let put_away = MarksChange {
        archived: Some(true),
        ..MarksChange::default()
    };
    for goes_on in [Waits, Works] {
        let refused = RunMarks::default().changed(put_away.clone(), turn(goes_on, 4), None);
        assert_eq!(refused, Err(MarksRefused::NotOver), "{goes_on:?}");
    }
    for seq in [0, 4] {
        let marks = RunMarks::default()
            .changed(put_away.clone(), turn(Over, seq), None)
            .unwrap();
        assert!(marks.is_archived(turn(Over, seq)));
        assert!(!marks.is_new(turn(Over, seq)), "{seq}");
        assert!(!marks.is_archived(turn(Works, seq)));
        assert!(!marks.is_archived(turn(Over, seq + 3)), "it ended anew");
        let brought_back = MarksChange {
            archived: Some(false),
            ..MarksChange::default()
        };
        let marks = marks.changed(brought_back, turn(Over, seq), None).unwrap();
        assert!(!marks.is_archived(turn(Over, seq)));
    }
}

#[test]
fn a_change_of_one_mark_leaves_the_others() {
    let marks = RunMarks {
        name: Some(RunName::parse("Small fix").unwrap()),
        session_names: second_called("Another try").session_names,
        note: Some(RunNote::parse("ask bob").unwrap()),
        pinned: true,
        archived_seq: Some(2),
        seen_seq: 2,
    };
    let over = turn(RunStands::Over, 2);
    let same = marks
        .clone()
        .changed(MarksChange::default(), over, None)
        .unwrap();
    assert_eq!(same, marks);
    let change = MarksChange {
        note: Some(None),
        pinned: Some(false),
        ..MarksChange::default()
    };
    let changed = marks.clone().changed(change, over, None).unwrap();
    let left = RunMarks {
        note: None,
        pinned: false,
        ..marks
    };
    assert_eq!(changed, left);
}

#[test]
fn a_name_is_one_line_that_shows_whole() {
    let (most, over) = ("n".repeat(80), "n".repeat(81));
    for (text, kept) in [
        (" Small fix ", Some("Small fix")),
        (most.as_str(), Some(most.as_str())),
        (over.as_str(), None),
        (" ", None),
        ("two\nlines", None),
        ("a\u{202e}b", None),
    ] {
        let name = RunName::parse(text).ok();
        assert_eq!(name.as_ref().map(RunName::as_str), kept, "{text:?}");
    }
}

#[test]
fn a_session_the_run_names_has_the_name_its_member_gives_it_until_they_take_it_back() {
    let sessions = sessions(2);
    let works = turn(RunStands::Works, 0);
    let named = second_called("Another try");
    assert_eq!(
        on_the_wire(&named.session_names),
        serde_json::json!({ "2": "Another try" })
    );
    let first_too = named
        .clone()
        .changed(naming([(1, Some("First try"))]), works, Some(&sessions))
        .unwrap();
    assert_eq!(
        on_the_wire(&first_too.session_names),
        serde_json::json!({ "1": "First try", "2": "Another try" })
    );
    let both = naming([(1, None), (2, Some("Last try"))]);
    let at_once = first_too.changed(both, works, Some(&sessions)).unwrap();
    assert_eq!(at_once, second_called("Last try"));

    for known in [Some(&sessions), None] {
        let marks = named.clone();
        let bare = marks.changed(naming([(2, None)]), works, known).unwrap();
        assert_eq!(bare, RunMarks::default());
        let again = bare.changed(naming([(2, None)]), works, known);
        assert_eq!(again, Ok(RunMarks::default()), "there is none any more");
    }

    let with_an_unknown_one = naming([(1, Some("First try")), (3, Some("Lost"))]);
    for (change, known) in [
        (with_an_unknown_one, Some(&sessions)),
        (naming([(1, Some("First try"))]), None),
    ] {
        let refused = named.clone().changed(change, works, known);
        assert_eq!(refused, Err(MarksRefused::UnknownSession), "{known:?}");
    }
}

#[test]
fn only_the_names_of_sessions_that_the_run_tells_of_are_shown() {
    let named = second_called("Another try");
    let shown = |count| on_the_wire(&named.session_names.shown_with(&sessions(count)));
    assert_eq!(shown(1), serde_json::json!({}));
    assert_eq!(shown(2), serde_json::json!({ "2": "Another try" }));
}

#[test]
fn another_member_reads_the_name_of_a_run_and_not_those_of_its_sessions() {
    let name = RunName::parse("Small fix").ok();
    let marks = RunMarks {
        name: name.clone(),
        ..second_called("Another try")
    };
    let read = RunMarks {
        name,
        ..RunMarks::default()
    };
    assert_eq!(marks.as_read_by_others(), read);
}
