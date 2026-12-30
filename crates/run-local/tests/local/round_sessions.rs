//! What a run's person says with the wish that its agent goes on in a new session.

use std::panic::{AssertUnwindSafe, catch_unwind};

use yw_domain::radar::BranchName;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::wishes::{ChosenAgents, WordsWish};
use yw_run::{Assignment, Bringing, Does};

use super::round_answers::{answers, says};
use super::round_merges::base_gets;
use super::round_steps::{pipeline, required, work};
use super::views::begun_from;
use super::*;
use crate::started_trees::bob_pushes;

/// How a prompt begins to tell of the work before a session.
const BEFORE: &str = "Another agent worked on this item before you";

/// `text`, with the wish that a new session begins with it.
pub(super) fn anew(text: &str) -> SaidToRun {
    SaidToRun {
        wish: Some(WordsWish::new(true, None).unwrap()),
        ..words(text)
    }
}

/// `progress` of a run whose pull request waits, taken up again to work on what its person `said`.
fn taken_up_for(progress: Progress, said: SaidToRun) -> Progress {
    taken_up_with(progress, said, None)
}

/// The same, with what the run `brings` into its branch before.
pub(super) fn taken_up_with(
    mut progress: Progress,
    said: SaidToRun,
    brings: Option<Bringing>,
) -> Progress {
    let up = TakenUp {
        place: progress.run.workplace().unwrap().clone(),
        said: Some(said),
        brings,
        goes_back: None,
        as_it_is: None,
    };
    let up = Step::TakenUp(Box::new(up));
    progress.run = progress.run.after(up, Spent::default()).unwrap();
    progress
}

/// The number of the session the run works in, and how many it has; zeros before the first.
pub(super) fn sessions(progress: &Progress) -> (u32, usize) {
    progress.sessions.as_ref().map_or((0, 0), |sessions| {
        (sessions.current().get(), sessions.all().len())
    })
}

/// An agent that says a different thing of its work each of the first two times.
const TWICE: &str = r#"1) echo 'fn refund() { skip_zero() }' > refund.rs; echo '{"title":"Skip them","why":"Nobody owes zero.","changes":["No fee for zero."],"summary":"Skipped refunds of zero.","assumptions":["Zero only."],"questions":[],"reply":"The browser was not run."}' ;;
     2) echo '// one button' >> refund.rs; echo 'Kept the button.' ;;
     *) echo '// named' >> refund.rs; echo 'Named the rule.' ;;"#;

#[test]
fn a_new_session_works_on_in_the_same_tree_and_is_told_all_the_work_before_it_and_the_template() {
    let reviewer = format!("2) {REVISE}\n{APPROVE}");
    let mut factory = Factory::new(TWICE, &reviewer, 1);
    let remote = &factory.bench.remote;
    fs::write(remote.join("pull_request_template.md"), "## Story\n").unwrap();
    git(remote, &["add", "."]);
    git(remote, &["commit", "-q", "-m", "A template"]);
    let progress = factory.work();
    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.by_template, Some(false));
    let place = progress.run.workplace().unwrap().clone();

    factory.settings.pull_request.template = true;
    let asked = OffsetDateTime::now_utc();
    let progress = factory.go_on(taken_up_for(progress, anew("Keep the old button.")), |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.run.workplace(), Some(&place));
    assert_eq!(progress.run.wish(), None);
    assert_eq!(progress.by_template, Some(true));
    let noted = progress.sessions.as_ref().unwrap();
    assert_eq!(sessions(&progress), (2, 2));
    assert!(noted.all()[0].began_at < asked && noted.all()[1].began_at >= asked);

    let agent = &factory.implementer;
    assert_eq!(
        (agent.session(2), agent.session(3)),
        ("".into(), "s-1".into())
    );
    let told = agent.prompt(2);
    for part in [
        BEFORE,
        "These files were changed so far:\n\n```\nrefund.rs\n```",
        "title:\nSkip them",
        "why:\nNobody owes zero.",
        "changes:\n- No fee for zero.",
        "summary:\nSkipped refunds of zero.",
        "assumptions:\n- Zero only.",
        "reply:\nThe browser was not run.",
        "Keep the old button.",
        "## Story",
    ] {
        assert!(told.contains(part), "no {part}\n{told}");
    }
    let sent_back = agent.prompt(3);
    assert!(
        !sent_back.contains(BEFORE) && !sent_back.contains("## Story"),
        "{sent_back}"
    );
}

#[test]
fn a_new_session_asked_for_while_an_agent_works_begins_once_that_is_done_and_is_saved_before_its_agent_starts()
 {
    // What the agent before left is in no commit yet.
    let leaves = "1) echo 'fn refund() { charge() }' > refund.rs; echo 'fn fee() {}' > fee.rs";
    let script = format!("{leaves}; echo '{BROKE_OFF}' ;;\n{RIGHT}");
    let factory = Factory::new(&script, APPROVE, 0);
    let at_work = State::Implementing(Assignment::Item);
    let asks = anew("Keep the old button.");
    factory.desk.says.replace(Some((at_work, asks)));
    let mut told = Vec::new();
    let progress = factory.work_with(|progress| {
        let now = (factory.implementer.calls(), sessions(progress));
        if told.last() != Some(&now) {
            told.push(now);
        }
    });
    assert_eq!(*progress.run.state(), published());
    let begun = [(0, (1, 1)), (1, (1, 1)), (1, (2, 2)), (2, (2, 2))];
    assert_eq!(told, begun);
    let told = factory.implementer.prompt(2);
    let files = "These files were changed so far:\n\n```\nfee.rs\nrefund.rs\n```";
    assert!(told.contains(files), "{told}");
}

#[test]
fn a_new_session_begins_only_where_its_agent_may_start() {
    for (budget, begun, calls) in [(2000, (1, 1), 1), (4000, (2, 2), 2)] {
        let mut factory = Factory::new(RIGHT_THEN_THE_BUTTON, APPROVE, 0);
        factory.settings.limits = Limits::new(
            time::Duration::hours(1),
            0,
            Some(Money::from_micros(budget)),
        )
        .unwrap();
        let progress = factory.work();
        let asks = anew("Keep the old button.");
        let progress = factory.go_on(taken_up_for(progress, asks), |_| {});
        assert_eq!(sessions(&progress), begun, "{budget}");
        assert_eq!(factory.implementer.calls(), calls, "{budget}");
    }
}

#[test]
fn a_run_whose_process_falls_before_the_first_answer_of_its_new_session_has_one_and_tells_it_all() {
    type IsThere = fn(&Progress) -> bool;
    let heard: IsThere = |progress| progress.run.wish().is_some();
    let begun: IsThere = |progress| sessions(progress) == (2, 2);
    for (falls, is_there) in [("once it heard the words", heard), ("once it began", begun)] {
        let factory = Factory::new(RIGHT_THEN_THE_BUTTON, APPROVE, 0);
        factory
            .desk
            .says
            .replace(Some((State::Checking, anew("Keep the old button."))));
        let mut saved = None;
        let fell = catch_unwind(AssertUnwindSafe(|| {
            factory.work_with(|progress| {
                if is_there(progress) {
                    saved = Some(serde_json::to_string(progress).unwrap());
                    panic!("the process fell {falls}");
                }
            })
        }));
        assert!(fell.is_err(), "{falls}");

        let saved: Progress = serde_json::from_str(&saved.unwrap()).unwrap();
        let progress = factory.go_on(saved, |_| {});
        assert_eq!(*progress.run.state(), published(), "{falls}");
        assert_eq!(sessions(&progress), (2, 2), "{falls}");
        let agent = &factory.implementer;
        assert_eq!((agent.calls(), agent.session(2)), (2, "".into()), "{falls}");
        let told = agent.prompt(2);
        for part in [BEFORE, "refund.rs\n```", "Skipped refunds of zero."] {
            assert!(told.contains(part), "{falls}: no {part}\n{told}");
        }
    }
}

#[test]
fn a_new_session_of_work_that_no_agent_began_is_the_first_one_and_of_an_older_yws_the_second() {
    let factory = Factory::new(RIGHT, APPROVE, 0);
    let said = anew("Keep the old button.");
    factory.desk.waits.replace(Some(said.clone()));
    let mut progress = factory.work();
    assert_eq!(sessions(&progress), (1, 1));
    assert_eq!(progress.run.wish(), None);
    let told = factory.implementer.prompt(1);
    assert!(told.contains("Keep the old button.") && !told.contains(BEFORE));

    // What an older yw wrote down names the conversation and no session.
    progress.sessions = None;
    let again = SaidToRun {
        key: SendingKey::parse("w-2").unwrap(),
        ..said
    };
    let progress = factory.go_on(taken_up_for(progress, again), |_| {});
    assert_eq!(sessions(&progress), (2, 2));
    assert_eq!(factory.implementer.session(2), "");
    assert!(factory.implementer.prompt(2).contains(BEFORE));
}

#[test]
fn a_new_session_that_answers_in_words_is_told_the_work_before_it_too() {
    let factory = Factory::new(&format!("*) {} ;;", says("Skip them.")), APPROVE, 0);
    let steps = pipeline(vec![
        ("plan", answers("Say how.")),
        ("agreed", Does::Approval),
        ("build", work("Do it as the plan says.")),
        ("checks", required()),
    ]);
    let at_work = State::Implementing(Assignment::Item);
    let asks = anew("Name the files.");
    factory.desk.says.replace(Some((at_work, asks)));
    let progress = factory.go_on(factory.prepared(&steps), |_| {});
    assert!(progress.run.waits_for_approval(), "{:?}", progress.run);
    assert_eq!(sessions(&progress), (2, 2));
    let agent = &factory.implementer;
    assert_eq!(
        (agent.work(2), agent.session(2)),
        ("answer".into(), "".into())
    );
    let told = agent.prompt(2);
    for part in [
        "It left no file of this repository changed",
        "reply:\nNo network.",
        "Name the files.",
    ] {
        assert!(told.contains(part), "no {part}\n{told}");
    }
}

#[test]
fn what_the_base_brings_into_the_tree_is_not_told_to_a_new_session_as_work_of_the_run() {
    let keeps_both = "echo 'fn refund() { skip_zero(); log() }' > refund.rs; echo 'Kept both.'";
    let script = RIGHT.replacen("*)", "1)", 1) + &format!("\n*) {keeps_both} ;;");
    let factory = Factory::new(&script, APPROVE, 0);
    let progress = factory.work();
    base_gets(&factory, "other.rs", "fn other() {}\n");
    let base = base_gets(&factory, "refund.rs", "fn refund() { log() }\n");

    let brings = Some(Bringing::of_base(base));
    let asked = taken_up_with(progress, anew("Keep the old button."), brings);
    let progress = factory.go_on(asked, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(sessions(&progress), (2, 2));
    let told = factory.implementer.prompt(2);
    let files = "These files were changed so far:\n\n```\nrefund.rs\n```";
    assert!(told.contains(files), "{told}");
}

#[test]
fn a_new_session_hears_of_no_file_that_only_the_work_the_run_began_from_or_its_base_changed() {
    let mut factory = Factory::new(RIGHT_THEN_THE_BUTTON, APPROVE, 0);
    let bobs = BranchName::parse("bob/7-zero").unwrap();
    let shown = bob_pushes(&factory.bench, bobs.as_str(), "bobs.rs", "Zero");
    let progress = factory.go_on(begun_from(&factory, &bobs, &shown), |_| {});
    assert_eq!(*progress.run.state(), published());

    let base = base_gets(&factory, "other.rs", "fn other() {}\n");
    factory.began_at = progress.run.agent_head().cloned();
    let brings = Some(Bringing::of_base(base));
    let asked = taken_up_with(progress, anew("Keep the old button."), brings);
    let progress = factory.go_on(asked, |_| {});
    assert_eq!(*progress.run.state(), published());
    let told = factory.implementer.prompt(2);
    let files = "These files were changed so far:\n\n```\nrefund.rs\n```";
    assert!(told.contains(files), "{told}");
}

/// `text`, with the wish that the agent of the profile `fast` goes on.
fn with_fast(text: &str) -> SaidToRun {
    let profile = Some(ProfileName::parse("fast").unwrap());
    let wish = WordsWish::new(false, Some(ChosenAgents { profile }));
    SaidToRun {
        wish: Some(wish.unwrap()),
        ..words(text)
    }
}

#[test]
fn work_that_other_agents_were_chosen_for_is_begun_by_nobody_before_they_take_it_over() {
    let factory = Factory::new(RIGHT_THEN_THE_BUTTON, APPROVE, 0);
    let asks = with_fast("Keep the old button.");
    factory.desk.says.replace(Some((State::Checking, asks)));
    let progress = factory.work();
    let at_words = State::Implementing(Assignment::Words);
    assert_eq!(
        (progress.run.state(), progress.run.goes_on()),
        (&at_words, true)
    );
    assert!(progress.run.awaits_agents().is_some());
    assert_eq!(factory.implementer.calls(), 1);
    let again = factory.go_on(progress.clone(), |_| {});
    assert_eq!(again, progress, "nor when the run is gone on with");
    assert_eq!(factory.implementer.calls(), 1);
}

#[test]
fn words_that_the_machine_cannot_do_leave_the_run_at_its_work_which_tells_why_while_they_wait() {
    let factory = Factory::new(RIGHT, APPROVE, 0);
    factory
        .desk
        .waits
        .replace(Some(with_fast("Keep the old button.")));
    factory.desk.unfit.set(Some(WhyPutOff::NoAgents));
    let why = |progress: &Progress| progress.sessions.as_ref()?.put_off().cloned();
    let mut told = Vec::new();
    let progress = factory.work_with(|progress| {
        let now = why(progress);
        if told.last() != Some(&now) {
            told.push(now);
        }
        // They are taken back while the work is reviewed.
        if *progress.run.state() == State::Reviewing {
            factory.desk.waits.replace(None);
        }
    });
    assert_eq!(*progress.run.state(), published());
    assert_eq!(
        (factory.implementer.calls(), progress.run.told()),
        (1, &[][..])
    );
    let put_off = PutOff {
        key: SendingKey::parse("w-1").unwrap(),
        why: WhyPutOff::NoAgents,
    };
    assert_eq!(told, [None, Some(put_off), None]);
}
