//! The contract of the runs members' machines report: one per key in a project, kept whole and
//! replaced whole, found by the items it works on.

use super::word_pictures::{keep_picture, picture};
use super::*;

use yw_app::ports::{StepPage, StepsOf};
use yw_domain::item::SendingKey;
use yw_domain::paths::RelPath;
use yw_domain::report::MachineId;
use yw_domain::retention::StepsPast;
use yw_domain::run::agents::{AgentProgramName, AgentWord, ProfileName, RunAgent};
use yw_domain::run::changes::{
    ChangeKind, ChangedFile, ChangedPath, ChangedSoFar, FilePatch, RunChanges,
};
use yw_domain::run::drift::ToldDrift;
use yw_domain::run::listener::RunMachine;
use yw_domain::run::pipeline::{PipelineName, PipelinePlace};
use yw_domain::run::sessions::{RunSession, RunSessions, SessionContext, SessionNumber};
use yw_domain::run::spending::{Measure, RunSpending};
use yw_domain::run::start_point::{Began, BeganFrom};
use yw_domain::run::step::{
    HelperEnd, Refusal, ReviewDecision, ReviewSaid, RunStep, RunStepBody, StepId, StepLine,
    StepText,
};
use yw_domain::run::story::{PublishedStory, Story};
use yw_domain::run::turns::TurnNumber;
use yw_domain::run::wishes::{ChosenAgents, WordsWish};
use yw_domain::run::words::{KeptWords, RunWords, SaidToRun, WordPictures, WordsStand};
use yw_domain::run::{
    ChecksTally, HelperWord, KeptRun, KeptSteps, RunItem, RunItems, RunKey, RunReason, RunReport,
    RunStanding, RunState,
};

contract!(
    a_run_is_kept_whole_and_replaced_whole,
    a_run_is_found_by_each_item_it_works_on_the_last_started_first,
    the_runs_of_a_member_that_are_not_over_are_read_the_last_started_first,
    a_run_naming_a_missing_member_or_item_fails_the_commit,
    steps_are_read_a_page_at_a_time_from_either_end_and_a_helpers_apart,
    steps_of_one_session_are_read_apart_and_those_of_no_told_one_are_of_the_first,
    steps_past_their_date_go_a_few_runs_at_a_time_and_their_runs_stay,
    what_only_a_member_may_read_of_their_runs_goes_and_no_other_members,
    what_is_said_to_a_run_is_kept_whole_and_replaced_whole,
    what_a_run_changed_is_kept_whole_and_the_run_is_read_with_how_much_it_was,
);

pub(super) fn key(text: &str) -> RunKey {
    RunKey::parse(text).unwrap()
}

/// Two sessions of a run, which works in the second: the first with nothing but what every session has,
/// the second with every field set.
fn sessions() -> RunSessions {
    let second = SessionNumber::new(2).unwrap();
    let program = AgentProgramName::parse("agent-one").unwrap();
    let list = vec![
        RunSession {
            number: SessionNumber::FIRST,
            agents: None,
            agent: RunAgent {
                program: program.clone(),
                model: None,
                effort: None,
            },
            began_at: at(3),
            context: None,
            shortened: 0,
        },
        RunSession {
            number: second,
            agents: Some(ProfileName::parse("fast").unwrap()),
            agent: RunAgent {
                program,
                model: Some(AgentWord::parse("north-2").unwrap()),
                effort: Some(AgentWord::parse("high").unwrap()),
            },
            began_at: at(5),
            context: Some(SessionContext::new(410_000.into(), 1_000_000.into()).unwrap()),
            shortened: 1,
        },
    ];
    RunSessions::new(second, list).unwrap()
}

/// A run of Alice's over, with every field set, on `items` in that order.
pub(super) fn over(name: &str, items: &[ItemId], started: i64) -> KeptRun {
    let named = items.iter().zip(1..).map(|(item, second)| RunItem {
        item: *item,
        claimed_at: Some(at(second)),
    });
    KeptRun {
        run: key(name),
        member: ALICE,
        report: RunReport {
            seq: 7,
            standing: RunStanding {
                state: RunState::Failed,
                held_up: true,
                round: 3,
                checks: Some(ChecksTally::new(4, 5).unwrap()),
            },
            reason: RunReason::of("the disk is full"),
            items: RunItems::new(named.collect()).unwrap(),
            machine: Some(RunMachine {
                id: MachineId::from_bits(7),
                host: HostName::parse("alice-mac").unwrap(),
            }),
            spending: Some(RunSpending {
                time_ms: Measure {
                    taken: 60_000.into(),
                    partial: true,
                    limit: Some(3_600_000.into()),
                },
                ..RunSpending::default()
            }),
            story: Some(PublishedStory {
                story: Story::new(
                    "Round the bill",
                    "Cents get lost.",
                    &["The sum is exact.".to_owned()],
                    &["tests".to_owned()],
                )
                .unwrap(),
                pull: PrRef::parse("acme/widgets#7").unwrap(),
                shared: true,
            }),
            pipeline: Some(
                PipelinePlace::new(
                    PipelineName::parse("bug").unwrap(),
                    PipelineName::parse("reproduce").unwrap(),
                    1,
                    5,
                )
                .unwrap(),
            ),
            sessions: Some(sessions()),
            began: Some(Began {
                base: Some(BranchName::parse("release/2").unwrap()),
                profile: None,
                from: Some(BeganFrom::Run(key("r-0123456789ab"))),
            }),
            drift: ToldDrift {
                target: Some(BranchName::parse("release/3").unwrap()),
                head: Some(CommitSha::parse(&"b".repeat(40)).unwrap()),
                unpublished: true,
                goes_back: true,
                without_files: true,
            }
            .drift(),
        },
        started_at: at(started),
        reported_at: at(started + 1),
        ended_at: Some(at(started + 2)),
        steps: KeptSteps {
            through: 120,
            weight: 4000,
            full: true,
            removed: true,
        },
        changed: None,
        turned_seq: 5,
    }
}

pub(super) async fn save(store: &Arc<dyn Store>, project: ProjectId, run: &KeptRun) {
    let mut tx = store.begin().await.unwrap();
    tx.save_reported_run(project, run).await.unwrap();
    tx.commit().await.unwrap();
}

async fn a_run_is_kept_whole_and_replaced_whole(store: Arc<dyn Store>) {
    seed(&store).await;
    let first = over("r-1", &[SECOND, FIRST], 10);
    save(&store, A, &first).await;
    let read = |run: &'static str, project| {
        let store = store.clone();
        async move {
            let mut tx = store.read().await.unwrap();
            tx.reported_run(project, &key(run)).await.unwrap()
        }
    };
    assert_eq!(read("r-1", A).await, Some(first.clone()));
    assert_eq!(read("r-1", B).await, None, "another project's");

    let bare = KeptRun {
        report: RunReport {
            seq: 8,
            standing: RunStanding {
                state: RunState::Implementing,
                held_up: false,
                round: 1,
                checks: None,
            },
            reason: None,
            items: RunItems::new(vec![RunItem {
                item: FIRST,
                claimed_at: None,
            }])
            .unwrap(),
            machine: None,
            spending: None,
            story: None,
            pipeline: None,
            sessions: None,
            began: None,
            drift: None,
        },
        ended_at: None,
        ..first
    };
    save(&store, A, &bare).await;
    assert_eq!(read("r-1", A).await, Some(bare));
}

async fn a_run_is_found_by_each_item_it_works_on_the_last_started_first(store: Arc<dyn Store>) {
    seed(&store).await;
    save(&store, A, &over("r-early", &[FIRST], 10)).await;
    save(&store, A, &over("r-both", &[SECOND, FIRST], 20)).await;
    let found = |items: &'static [ItemId]| {
        let store = store.clone();
        async move {
            let asked = items.iter().copied().collect();
            let mut tx = store.read().await.unwrap();
            let runs = tx.runs_on_items(A, &asked).await.unwrap();
            runs.into_iter()
                .map(|run| run.run.to_string())
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(found(&[FIRST]).await, ["r-both", "r-early"]);
    assert_eq!(found(&[SECOND]).await, ["r-both"]);
    assert_eq!(found(&[FIRST, SECOND]).await, ["r-both", "r-early"]);
    assert!(found(&[THIRD]).await.is_empty());
}

async fn the_runs_of_a_member_that_are_not_over_are_read_the_last_started_first(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let going_on = |name: &str, member, items: &[ItemId], started| {
        let mut run = over(name, items, started);
        run.report.standing.state = RunState::WaitingForPerson;
        KeptRun {
            member,
            ended_at: None,
            ..run
        }
    };
    let early = going_on("r-early", ALICE, &[FIRST], 10);
    let late = going_on("r-late", ALICE, &[SECOND, FIRST], 20);
    for run in [
        &early,
        &late,
        &over("r-over", &[FIRST], 30),
        &going_on("r-bobs", BOB, &[FIRST], 40),
    ] {
        save(&store, A, run).await;
    }
    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.open_runs_of(A, ALICE).await.unwrap(), [late, early]);
    assert_eq!(tx.open_runs_of(B, ALICE).await.unwrap(), []);
}

async fn a_run_naming_a_missing_member_or_item_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let nobodys = KeptRun {
        member: DAVE,
        ..over("r-1", &[FIRST], 10)
    };
    for run in [nobodys, over("r-2", &[GADGET], 10)] {
        let mut tx = store.begin().await.unwrap();
        tx.save_reported_run(A, &run).await.unwrap();
        assert!(tx.commit().await.is_err(), "{}", run.run);
    }
}

fn step(seq: u64, agent: Option<&str>, body: RunStepBody) -> RunStep {
    RunStep {
        seq,
        at: at(100),
        agent: agent.map(|agent| StepId::parse(agent).unwrap()),
        session: None,
        turn: None,
        body,
    }
}

fn said(seq: u64, agent: Option<&str>) -> RunStep {
    let text = StepText::of("Rounded the bill");
    step(seq, agent, RunStepBody::Said { text, review: None })
}

/// Keeps the run with these steps of it.
async fn save_steps(store: &Arc<dyn Store>, run: &KeptRun, steps: &[RunStep]) {
    let mut tx = store.begin().await.unwrap();
    tx.save_reported_run(A, run).await.unwrap();
    tx.add_run_steps(A, &run.run, steps).await.unwrap();
    tx.commit().await.unwrap();
}

async fn steps_are_read_a_page_at_a_time_from_either_end_and_a_helpers_apart(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let started = RunStepBody::HelperStarted {
        helper: StepId::parse("h-1").unwrap(),
        call: None,
        role: StepLine::parse("Explore").unwrap(),
        title: StepLine::parse("Read the bill").unwrap(),
        task: StepText::of("Read it all"),
    };
    let ended = RunStepBody::HelperEnded {
        helper: StepId::parse("h-1").unwrap(),
        state: HelperEnd::Done,
        summary: Some(StepText::of("It is read")),
    };
    let refused = RunStepBody::Answered {
        call: StepId::parse("c-1").unwrap(),
        failed: true,
        exit: None,
        refused: Some(Refusal::CanAllow),
        output: StepText::of("Not allowed"),
    };
    let found = (RelPath::parse("src/bill.rs").unwrap(), 7, "Cents get lost");
    let reviewed = RunStepBody::Said {
        text: StepText::of("Not yet"),
        review: Some(ReviewSaid::of(ReviewDecision::Revise, [found])),
    };
    let steps = [
        said(1, None),
        step(2, None, started),
        RunStep {
            session: Some(SessionNumber::FIRST),
            ..step(3, Some("h-1"), refused)
        },
        step(4, None, ended),
        said(5, Some("h-2")),
        RunStep {
            session: Some(SessionNumber::new(2).unwrap()),
            turn: TurnNumber::new(4).ok(),
            ..step(6, None, reviewed)
        },
    ];
    let run = over("r-1", &[FIRST], 10);
    save_steps(&store, &run, &steps).await;
    let other = over("r-2", &[FIRST], 10);
    save_steps(&store, &other, &[said(1, None)]).await;
    let mut tx = store.read().await.unwrap();
    let helper = StepsOf::Helper(StepId::parse("h-1").unwrap());
    for (whose, page, numbers) in [
        (&StepsOf::Agent, StepPage::Last, [4, 6]),
        (&StepsOf::Agent, StepPage::Before(6), [2, 4]),
        (&StepsOf::Agent, StepPage::After(1), [2, 4]),
        (&helper, StepPage::Last, [3, 4]),
        (&helper, StepPage::Before(4), [2, 3]),
    ] {
        let read = tx
            .run_steps(A, &run.run, whose, None, page, 2)
            .await
            .unwrap();
        let expected = numbers.map(|seq| steps[usize::try_from(seq - 1).unwrap()].clone());
        assert_eq!(read, expected, "{whose:?} {page:?}");
    }
    let words = tx.run_helper_words(A, &run.run, None).await.unwrap();
    let said = steps.iter().filter_map(HelperWord::of);
    assert_eq!(words, said.collect::<Vec<_>>());
    let kept = tx.reported_run(A, &run.run).await.unwrap().unwrap();
    assert!(!kept.steps.removed);
}

async fn steps_of_one_session_are_read_apart_and_those_of_no_told_one_are_of_the_first(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let number = |number| SessionNumber::new(number).unwrap();
    let of = |session, step| RunStep {
        session: Some(number(session)),
        ..step
    };
    let started = |helper: &str| RunStepBody::HelperStarted {
        helper: StepId::parse(helper).unwrap(),
        call: None,
        role: StepLine::parse("Explore").unwrap(),
        title: StepLine::parse("Read the bill").unwrap(),
        task: StepText::of("Read it all"),
    };
    let steps = [
        said(1, None),
        step(2, None, started("h-1")),
        of(2, said(3, None)),
        of(2, step(4, None, started("h-2"))),
        said(5, Some("h-1")),
        of(1, said(6, None)),
        of(2, said(7, None)),
        of(2, said(8, Some("h-1"))),
        of(2, said(9, None)),
    ];
    let run = over("r-1", &[FIRST], 10);
    save_steps(&store, &run, &steps).await;
    let mut tx = store.read().await.unwrap();
    let helper = StepsOf::Helper(StepId::parse("h-1").unwrap());
    for (session, whose, page, numbers) in [
        (1, &StepsOf::Agent, StepPage::Last, vec![2, 6]),
        (2, &StepsOf::Agent, StepPage::Before(9), vec![4, 7]),
        (2, &StepsOf::Agent, StepPage::After(0), vec![3, 4]),
        (1, &helper, StepPage::Last, vec![2, 5]),
        (3, &StepsOf::Agent, StepPage::Last, vec![]),
    ] {
        let read = tx
            .run_steps(A, &run.run, whose, Some(number(session)), page, 2)
            .await
            .unwrap();
        let read: Vec<u64> = read.iter().map(|step| step.seq).collect();
        assert_eq!(read, numbers, "{session} {whose:?} {page:?}");
    }
    for (session, helper) in [(1, "h-1"), (2, "h-2")] {
        let words = tx
            .run_helper_words(A, &run.run, Some(number(session)))
            .await
            .unwrap();
        let told = steps.iter().filter_map(HelperWord::of);
        let told: Vec<_> = told.filter(|word| word.helper.as_str() == helper).collect();
        assert_eq!(words, told, "{session}");
    }
}

fn words(text: &str, said_at: OffsetDateTime, stand: WordsStand) -> KeptWords {
    KeptWords {
        said: SaidToRun {
            key: SendingKey::parse("w-1").unwrap(),
            text: RunWords::parse(text).unwrap(),
            pictures: WordPictures::default(),
            wish: None,
        },
        said_at,
        stand,
        too_old_came_at: None,
    }
}

/// Keeps words for each of `runs`.
async fn speak_to(store: &Arc<dyn Store>, runs: &[KeptRun]) {
    let mut tx = store.begin().await.unwrap();
    for run in runs {
        let words = words("Keep the old button.", at(11), WordsStand::Waiting);
        tx.save_run_words(A, &run.run, &words).await.unwrap();
    }
    tx.commit().await.unwrap();
}

/// The runs of the project that something waits to be heard by.
async fn spoken_to(store: &Arc<dyn Store>, runs: &[KeptRun]) -> Vec<String> {
    let mut tx = store.read().await.unwrap();
    let mut found = Vec::new();
    for run in runs {
        if tx.run_words(A, &run.run).await.unwrap().is_some() {
            found.push(run.run.to_string());
        }
    }
    found
}

/// Keeps a picture that no words name for each of `runs`.
async fn show_to(store: &Arc<dyn Store>, runs: &[KeptRun]) {
    let mut tx = store.begin().await.unwrap();
    for run in runs {
        keep_picture(tx.as_mut(), &run.run, &picture("p-1", 3), 11).await;
    }
    tx.commit().await.unwrap();
}

/// The runs of the project with a picture for their agent.
async fn shown_to(store: &Arc<dyn Store>, runs: &[KeptRun]) -> Vec<String> {
    let mut tx = store.read().await.unwrap();
    let mut found = Vec::new();
    for run in runs {
        if tx.count_word_pictures(A, &run.run).await.unwrap() > 0 {
            found.push(run.run.to_string());
        }
    }
    found
}

/// A change of one file up to the commit `head`.
fn changes(head: &str, added: u32) -> RunChanges {
    let file = ChangedFile {
        path: ChangedPath::parse("src/refund \"rules\".rs").unwrap(),
        from: None,
        kind: ChangeKind::Changed,
        added,
        removed: 1,
        patch: FilePatch::Text("@@ -1 +1 @@\n-a\n+б\n".to_owned()),
    };
    let sha = |name| CommitSha::parse(name).unwrap();
    RunChanges::of(sha("aaaaaaa"), sha(head), vec![file])
}

/// Keeps a change for each of `runs`.
async fn change_by(store: &Arc<dyn Store>, runs: &[KeptRun]) {
    let mut tx = store.begin().await.unwrap();
    for run in runs {
        let changes = changes("bbbbbbb", 2);
        tx.save_run_changes(A, &run.run, &changes).await.unwrap();
    }
    tx.commit().await.unwrap();
}

/// The runs of the project whose changes are kept.
async fn with_changes(store: &Arc<dyn Store>, runs: &[KeptRun]) -> Vec<String> {
    let mut tx = store.read().await.unwrap();
    let mut found = Vec::new();
    for run in runs {
        if tx.run_changes(A, &run.run).await.unwrap().is_some() {
            found.push(run.run.to_string());
        }
    }
    found
}

async fn what_a_run_changed_is_kept_whole_and_the_run_is_read_with_how_much_it_was(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let runs = [over("r-1", &[FIRST], 10), over("r-2", &[FIRST], 11)];
    for run in &runs {
        save(&store, A, run).await;
    }
    change_by(&store, &runs).await;
    let later = changes("ccccccc", 5);
    let mut tx = store.begin().await.unwrap();
    tx.save_run_changes(A, &runs[0].run, &later).await.unwrap();
    tx.commit().await.unwrap();
    // A later report of the run says nothing of its changes, and takes none away.
    save(&store, A, &runs[0]).await;

    let mut tx = store.read().await.unwrap();
    let read = tx.run_changes(A, &runs[0].run).await.unwrap();
    assert_eq!(read.as_ref(), Some(&later));
    let on_item = tx.runs_on_items(A, &BTreeSet::from([FIRST])).await.unwrap();
    let changed = on_item.iter().map(|run| run.changed);
    let expected = [(1, changes("bbbbbbb", 2)), (2, later)].map(|(told, changes)| {
        let tally = changes.tally();
        Some(ChangedSoFar { told, tally })
    });
    assert_eq!(changed.collect::<Vec<_>>(), expected);
}

async fn what_is_said_to_a_run_is_kept_whole_and_replaced_whole(store: Arc<dyn Store>) {
    seed(&store).await;
    let runs = [over("r-1", &[FIRST], 10), over("r-2", &[FIRST], 10)];
    let mut tx = store.begin().await.unwrap();
    for run in &runs {
        tx.save_reported_run(A, run).await.unwrap();
    }
    tx.commit().await.unwrap();
    speak_to(&store, &runs).await;
    let run = &runs[0].run;
    let mut tx = store.begin().await.unwrap();
    let profile = ProfileName::parse("fast").ok();
    let wish = WordsWish::new(true, Some(ChosenAgents { profile })).unwrap();
    for (stand, too_old_came_at, wish) in [
        (WordsStand::Asked(at(12)), None, Some(wish)),
        (WordsStand::Heard(at(13)), None, None),
        (WordsStand::Waiting, Some(at(14)), None),
        (WordsStand::Waiting, None, None),
    ] {
        let mut changed = KeptWords {
            too_old_came_at,
            ..words("Keep it.\nAnd say why.", at(12), stand)
        };
        changed.said.wish = wish;
        tx.save_run_words(A, run, &changed).await.unwrap();
        assert_eq!(tx.run_words(A, run).await.unwrap(), Some(changed));
    }
    tx.delete_run_words(A, run).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(spoken_to(&store, &runs).await, ["r-2"]);
}

/// The runs of the project that still have steps.
async fn with_steps(store: &Arc<dyn Store>, runs: &[KeptRun]) -> Vec<String> {
    let mut tx = store.read().await.unwrap();
    let mut found = Vec::new();
    for run in runs {
        let kept = tx.reported_run(A, &run.run).await.unwrap().unwrap();
        assert_eq!(kept.steps.through, run.steps.through, "{}", run.run);
        if !kept.steps.removed {
            found.push(run.run.to_string());
        }
    }
    found
}

async fn steps_past_their_date_go_a_few_runs_at_a_time_and_their_runs_stay(store: Arc<dyn Store>) {
    seed(&store).await;
    // Each was reported a second after it started, and ended a second after that.
    let ended = |name: &str, started| over(name, &[FIRST], started);
    let silent = |name: &str, started| KeptRun {
        ended_at: None,
        ..over(name, &[FIRST], started)
    };
    let runs = [
        ended("r-ended-1", 37),
        ended("r-ended-2", 37),
        ended("r-ended-lately", 38),
        silent("r-silent", 18),
        silent("r-silent-lately", 19),
        silent("r-spoken-to-lately", 18),
    ];
    for run in &runs {
        save_steps(&store, run, &[said(1, None)]).await;
    }
    speak_to(&store, &runs).await;
    show_to(&store, &runs).await;
    change_by(&store, &runs).await;
    let past = StepsPast {
        ended: at(40),
        silent: at(20),
    };
    let lately = words("Go on.", past.silent, WordsStand::Waiting);
    let mut tx = store.begin().await.unwrap();
    tx.save_run_words(A, &runs[5].run, &lately).await.unwrap();
    tx.commit().await.unwrap();
    let mut gone = Vec::new();
    for _ in 0..3 {
        let mut tx = store.begin().await.unwrap();
        gone.push(tx.delete_old_run_steps(A, &past, 2).await.unwrap());
        tx.commit().await.unwrap();
    }
    assert_eq!(gone, [2, 2, 0]);
    assert_eq!(
        with_steps(&store, &runs).await,
        ["r-ended-lately", "r-silent-lately"]
    );
    assert_eq!(
        spoken_to(&store, &runs).await,
        ["r-ended-lately", "r-silent-lately", "r-spoken-to-lately"]
    );
    assert_eq!(
        shown_to(&store, &runs).await,
        ["r-ended-lately", "r-silent-lately"]
    );
    assert_eq!(
        with_changes(&store, &runs).await,
        ["r-ended-lately", "r-silent-lately"]
    );
}

/// The runs of the project whose report is kept with what `holds` looks for.
async fn told_with(
    store: &Arc<dyn Store>,
    runs: &[KeptRun],
    holds: fn(&RunReport) -> bool,
) -> Vec<String> {
    let mut tx = store.read().await.unwrap();
    let mut found = Vec::new();
    for run in runs {
        let kept = tx.reported_run(A, &run.run).await.unwrap().unwrap();
        if holds(&kept.report) {
            found.push(run.run.to_string());
        }
    }
    found
}

async fn what_only_a_member_may_read_of_their_runs_goes_and_no_other_members(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let own = |name: &str, member| {
        let mut run = over(name, &[FIRST], 10);
        run.member = member;
        run.report.story.as_mut().unwrap().shared = false;
        run
    };
    let told_to_all = over("r-alices-told-to-all", &[FIRST], 10);
    let runs = [own("r-alices", ALICE), told_to_all, own("r-bobs", BOB)];
    for run in &runs {
        save_steps(&store, run, &[said(1, None)]).await;
    }
    speak_to(&store, &runs).await;
    show_to(&store, &runs).await;
    change_by(&store, &runs).await;
    let mut tx = store.begin().await.unwrap();
    tx.delete_run_steps_of(A, ALICE).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(with_steps(&store, &runs).await, ["r-bobs"]);
    assert_eq!(spoken_to(&store, &runs).await, ["r-bobs"]);
    assert_eq!(shown_to(&store, &runs).await, ["r-bobs"]);
    assert_eq!(with_changes(&store, &runs).await, ["r-bobs"]);
    assert_eq!(
        told_with(&store, &runs, |report| report.story.is_some()).await,
        ["r-alices-told-to-all", "r-bobs"]
    );
    let took: fn(&RunReport) -> bool = |report| report.spending.is_some();
    let talked: fn(&RunReport) -> bool = |report| report.sessions.is_some();
    let began: fn(&RunReport) -> bool = |report| report.began.is_some();
    let apart: fn(&RunReport) -> bool = |report| report.drift.is_some();
    for theirs_alone in [took, talked, began, apart] {
        assert_eq!(told_with(&store, &runs, theirs_alone).await, ["r-bobs"]);
    }
}
