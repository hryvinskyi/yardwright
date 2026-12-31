use super::agents::{AgentProgramName, RunAgent};
use super::drift::ToldDrift;
use super::listener::RunMachine;
use super::pipeline::{PipelineName, PipelinePlace};
use super::sessions::{RunSession, RunSessions, SessionNumber};
use super::spending::Amount;
use super::start_point::Began;
use super::story::{PublishedStory, Story};
use super::*;
use crate::claim::ClaimInstance;
use crate::ids::MemberId;
use crate::item::SendingKey;
use crate::radar::BranchName;
use crate::report::MachineId;
use crate::review::PrRef;
use crate::session::HostName;
use crate::testing::{ALICE, BOB, at};

const ITEM: ItemId = ItemId(42);
const RELATED: ItemId = ItemId(43);

fn standing(state: RunState) -> RunStanding {
    RunStanding {
        state,
        held_up: false,
        round: 1,
        checks: None,
    }
}

fn items(claimed: Option<i64>) -> RunItems {
    RunItems::new(vec![RunItem {
        item: ITEM,
        claimed_at: claimed.map(at),
    }])
    .unwrap()
}

fn report(seq: u64) -> RunReport {
    RunReport {
        seq,
        standing: standing(RunState::Implementing),
        reason: None,
        items: items(Some(0)),
        machine: None,
        spending: None,
        story: None,
        pipeline: None,
        sessions: None,
        began: None,
        drift: None,
    }
}

/// The run keeps work that its pull request does not show, and nothing else differs.
fn unpublished() -> Option<PullDrift> {
    let told = ToldDrift {
        unpublished: true,
        ..ToldDrift::default()
    };
    told.drift()
}

/// The step `number` of two, called `step`, of the pipeline `bug`.
fn place(step: &str, number: u32) -> PipelinePlace {
    let named = |text| PipelineName::parse(text).unwrap();
    PipelinePlace::new(named("bug"), named(step), number, 2).unwrap()
}

/// The story of a change made because of `why`.
fn story(why: &str, shared: bool) -> PublishedStory {
    PublishedStory {
        story: Story::new("Skip refunds", why, &[], &[]).unwrap(),
        pull: PrRef::parse("acme/widgets#7").unwrap(),
        shared,
    }
}

fn alice_mac() -> RunMachine {
    RunMachine {
        id: MachineId::from_bits(1),
        host: HostName::parse("alice-mac").unwrap(),
    }
}

/// The one session of a run whose program shortened the talk `shortened` times.
fn sessions(shortened: u32) -> RunSessions {
    let only = RunSession {
        number: SessionNumber::FIRST,
        agents: None,
        agent: RunAgent {
            program: AgentProgramName::parse("Agent One").unwrap(),
            model: None,
            effort: None,
        },
        began_at: at(0),
        context: None,
        shortened,
    };
    RunSessions::new(SessionNumber::FIRST, vec![only]).unwrap()
}

/// A run of `member` that claimed the item `claimed` minutes after the fixed instant.
fn kept(key: &str, member: MemberId, claimed: i64, started: i64, ended: Option<i64>) -> KeptRun {
    KeptRun {
        run: RunKey::parse(key).unwrap(),
        member,
        report: RunReport {
            items: items(Some(claimed)),
            ..report(1)
        },
        started_at: at(started),
        reported_at: at(started),
        ended_at: ended.map(at),
        steps: KeptSteps::default(),
        changed: None,
        turned_seq: 0,
    }
}

fn claim_of(member: MemberId, claimed: i64) -> ClaimInstance {
    ClaimInstance {
        item: ITEM,
        member,
        claimed_at: at(claimed),
    }
}

#[test]
fn a_runs_key_is_a_file_name_everywhere() {
    let longest = "a".repeat(RunKey::MAX_CHARS);
    for good in ["r-1", "0", longest.as_str()] {
        assert!(RunKey::parse(good).is_ok(), "{good}");
    }
    let too_long = "a".repeat(RunKey::MAX_CHARS + 1);
    for bad in ["", "-a", "A", "a b", "a/b", "../a", "a.b", &too_long] {
        assert_eq!(RunKey::parse(bad), Err(RunKeyError::Malformed), "{bad}");
    }
}

#[test]
fn the_hold_on_an_answered_item_is_known_by_its_run_whatever_key_that_has() {
    let longest = "r".repeat(RunKey::MAX_CHARS);
    for run in ["r-1", longest.as_str()] {
        let key = answered_hold_key(&RunKey::parse(run).unwrap());
        assert_eq!(key, SendingKey::parse(&format!("answered-{run}")).unwrap());
    }
}

#[test]
fn only_a_key_of_the_form_yw_makes_counts_as_made() {
    for (key, made) in [
        ("r-0123456789ab", true),
        ("r-0123456789a", false),
        ("r-0123456789abc", false),
        ("r-0123456789ag", false),
        ("s-0123456789ab", false),
        ("capabilities", false),
    ] {
        assert_eq!(RunKey::parse(key).unwrap().is_made(), made, "{key}");
    }
}

#[test]
fn a_tally_counts_a_check_at_least_and_no_more_passed_than_ran() {
    assert!(ChecksTally::new(5, 5).is_ok());
    assert!(ChecksTally::new(0, 1).is_ok());
    assert_eq!(ChecksTally::new(6, 5), Err(InvalidTally));
    assert_eq!(ChecksTally::new(0, 0), Err(InvalidTally));
}

#[test]
fn a_reason_made_of_any_text_is_one_line_cut_to_the_longest() {
    let of = |text: &str| RunReason::of(text).map(String::from);
    assert_eq!(
        of("  the disk is full:\n\tno space \u{1b} left\r\n"),
        Some("the disk is full: no space left".to_owned())
    );
    assert_eq!(of(" \n "), None);
    let long = "é".repeat(RunReason::MAX_CHARS + 1);
    assert_eq!(
        of(&long).map(|text| text.chars().count()),
        Some(RunReason::MAX_CHARS)
    );
}

#[test]
fn a_run_works_on_one_item_at_least_and_names_none_twice() {
    let some = |ids: std::ops::RangeInclusive<u64>| {
        let named = ids.map(|id| RunItem {
            item: ItemId(id),
            claimed_at: None,
        });
        named.collect::<Vec<_>>()
    };
    assert!(RunItems::new(some(1..=20)).is_ok());
    assert_eq!(RunItems::new(some(1..=21)), Err(RunItemsError));
    assert_eq!(RunItems::new(Vec::new()), Err(RunItemsError));
    let twice = [some(1..=1), some(1..=1)].concat();
    assert_eq!(RunItems::new(twice), Err(RunItemsError));
}

#[test]
fn a_report_no_later_than_the_one_kept_changes_nothing() {
    let kept = report(7);
    let other = |seq| RunReport {
        standing: standing(RunState::Checking),
        ..report(seq)
    };
    assert_eq!(decide_report(Some(&kept), &other(6)), Reported::Known);
    assert_eq!(decide_report(Some(&kept), &other(7)), Reported::Known);
    assert_eq!(
        decide_report(Some(&kept), &other(8)),
        Reported::Taken { moved: true }
    );
}

#[test]
fn a_later_report_moves_the_run_when_others_see_it_differ() {
    let kept = report(1);
    let moved = |change: fn(&mut RunReport)| {
        let mut next = report(2);
        change(&mut next);
        decide_report(Some(&kept), &next)
    };
    let seen: [fn(&mut RunReport); 6] = [
        |next| next.standing.state = RunState::Checking,
        |next| next.standing.held_up = true,
        |next| next.standing.round = 2,
        |next| next.standing.checks = Some(ChecksTally::new(4, 5).unwrap()),
        |next| next.items = items(None),
        |next| {
            next.items = RunItems::new(vec![
                RunItem {
                    item: ITEM,
                    claimed_at: Some(at(0)),
                },
                RunItem {
                    item: RELATED,
                    claimed_at: None,
                },
            ])
            .unwrap();
        },
    ];
    for (index, change) in seen.into_iter().enumerate() {
        assert_eq!(moved(change), Reported::Taken { moved: true }, "{index}");
    }
    let unseen: [fn(&mut RunReport); 6] = [
        |next| next.reason = RunReason::of("the disk is full"),
        |next| next.machine = Some(alice_mac()),
        |next| next.spending = Some(RunSpending::default()),
        |next| next.sessions = Some(sessions(1)),
        |next| next.began = Some(Began::default()),
        |next| next.drift = unpublished(),
    ];
    for (index, change) in unseen.into_iter().enumerate() {
        assert_eq!(moved(change), Reported::Taken { moved: false }, "{index}");
    }
    assert_eq!(decide_report(None, &kept), Reported::Taken { moved: true });
}

#[test]
fn a_run_moves_when_it_stands_on_another_step_of_its_pipeline() {
    let told = |seq, pipeline| RunReport {
        pipeline,
        ..report(seq)
    };
    let first = || Some(place("tests", 1));
    for (before, after, moved) in [
        (None, first(), true),
        (first(), Some(place("checks", 2)), true),
        (first(), first(), false),
    ] {
        let decided = decide_report(Some(&told(1, before.clone())), &told(2, after.clone()));
        assert_eq!(
            decided,
            Reported::Taken { moved },
            "{before:?} to {after:?}"
        );
    }
}

#[test]
fn a_story_moves_the_run_when_the_one_others_read_differs() {
    let told = |seq, story| RunReport {
        story,
        ..report(seq)
    };
    let shared = |why| Some(story(why, true));
    let kept_back = |why| Some(story(why, false));
    for (before, after, moved) in [
        (None, shared("They cost."), true),
        (shared("They cost."), shared("They cost a fee."), true),
        (shared("They cost."), kept_back("They cost."), true),
        (kept_back("They cost."), shared("They cost."), true),
        (shared("They cost."), shared("They cost."), false),
        (
            kept_back("They cost."),
            kept_back("They cost a fee."),
            false,
        ),
    ] {
        let decided = decide_report(Some(&told(1, before.clone())), &told(2, after.clone()));
        assert_eq!(
            decided,
            Reported::Taken { moved },
            "{before:?} to {after:?}"
        );
    }
}

#[test]
fn a_story_is_told_to_another_member_only_when_it_is_shared() {
    for shared in [false, true] {
        let mut run = kept("r-1", ALICE, 0, 0, None);
        run.report.story = Some(story("They cost a fee.", shared));
        let theirs = run.clone().as_read_by(BOB).report.story;
        assert_eq!(theirs, run.report.story.clone().filter(|_| shared));
        assert_eq!(run.clone().as_read_by(ALICE).report, run.report);
    }
}

#[test]
fn what_only_the_member_who_runs_it_may_know_of_a_run_is_told_to_nobody_else() {
    let mut run = kept("r-1", ALICE, 0, 0, None);
    run.report.machine = Some(alice_mac());
    run.report.spending = Some(RunSpending::default());
    run.report.sessions = Some(sessions(0));
    run.report.began = Some(Began::default());
    run.report.drift = unpublished();
    let theirs = run.clone().as_read_by(BOB).report;
    assert_eq!((theirs.machine, theirs.spending), (None, None));
    assert_eq!((theirs.sessions, theirs.began), (None, None));
    assert_eq!(theirs.drift, None);
    assert_eq!(run.clone().as_read_by(ALICE).report, run.report);
}

#[test]
fn how_a_pull_request_went_apart_from_its_run_is_news_to_its_member_whenever_it_differs() {
    let told = |drift| {
        let mut run = kept("r-1", ALICE, 0, 0, None);
        run.report.drift = drift;
        run
    };
    let moved = || {
        let target = Some(BranchName::parse("release/2").unwrap());
        ToldDrift {
            target,
            ..ToldDrift::default()
        }
        .drift()
    };
    assert!(told(moved()).tells_of_drift_since(None), "a first report");
    for (before, after, is_news) in [
        (None, moved(), true),
        (moved(), unpublished(), true),
        (moved(), None, true),
        (moved(), moved(), false),
        (None, None, false),
    ] {
        let told = told(after.clone()).tells_of_drift_since(Some(&told(before.clone())));
        assert_eq!(told, is_news, "{before:?} to {after:?}");
    }
}

#[test]
fn an_amount_no_browser_holds_exactly_is_the_largest_it_does() {
    let read = |text| serde_json::from_str::<Amount>(text).map(u64::from);
    assert_eq!(read("9007199254740991").unwrap(), 9_007_199_254_740_991);
    assert_eq!(read("9007199254740992").unwrap(), 9_007_199_254_740_991);
}

#[test]
fn a_report_is_read_and_written_without_the_fields_it_has_nothing_to_say_in() {
    let written = serde_json::to_value(report(1)).unwrap();
    assert_eq!(
        [
            "machine", "spending", "story", "pipeline", "sessions", "began", "drift"
        ]
        .map(|field| written.get(field)),
        [None; 7]
    );
    assert_eq!(
        serde_json::from_value::<RunReport>(written).unwrap(),
        report(1)
    );
}

#[test]
fn a_claim_belongs_to_the_run_that_took_it_and_to_no_other() {
    let run = kept("r-1", ALICE, 10, 5, None);
    let found = |claim: ClaimInstance| run_of_claim(&claim, [&run]).is_some();
    assert!(found(claim_of(ALICE, 10)));
    assert!(!found(claim_of(BOB, 10)), "another member took it over");
    assert!(!found(claim_of(ALICE, 11)), "claimed again later");
    let of_another_item = ClaimInstance {
        item: RELATED,
        ..claim_of(ALICE, 10)
    };
    assert!(!found(of_another_item));
}

#[test]
fn of_two_runs_under_one_claim_the_one_that_goes_on_is_shown_then_the_last_started() {
    let shown = |runs: [KeptRun; 2]| {
        run_of_claim(&claim_of(ALICE, 0), &runs).map(|run| run.run.to_string())
    };
    let over = || kept("over", ALICE, 0, 9, Some(12));
    let earlier = || kept("earlier", ALICE, 0, 3, Some(4));
    let on = || kept("on", ALICE, 0, 1, None);
    assert_eq!(shown([over(), on()]).as_deref(), Some("on"));
    assert_eq!(shown([earlier(), over()]).as_deref(), Some("over"));
}

#[test]
fn a_run_ended_when_it_was_first_reported_over() {
    let reported = |before: Option<&KeptRun>, state, minutes| {
        let next = RunReport {
            standing: standing(state),
            ..report(1)
        };
        let key = RunKey::parse("r-1").unwrap();
        KeptRun::reported(before, key, ALICE, next, at(minutes))
    };
    let working = reported(None, RunState::Implementing, 1);
    assert_eq!((working.started_at, working.ended_at), (at(1), None));
    let over = reported(Some(&working), RunState::Merged, 5);
    assert_eq!((over.started_at, over.ended_at), (at(1), Some(at(5))));
    let again = reported(Some(&over), RunState::Merged, 9);
    assert_eq!((again.reported_at, again.ended_at), (at(9), Some(at(5))));
}
