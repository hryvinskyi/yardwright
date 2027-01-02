//! A run whose agent answers in words, and whose person approves an answer or says what to change.

use serde_json::json;

use super::*;

#[path = "answer_prompt_tests.rs"]
mod answer_prompt_tests;

#[path = "run/answers_tests.rs"]
mod answers_tests;

#[path = "handing_over_tests.rs"]
mod handing_over_tests;

#[path = "run/turns_tests.rs"]
mod turns_tests;

#[path = "run/words_tests.rs"]
mod words_tests;

const PLAN: &str = "Skip refunds of zero in src/refund.rs.";
const CHANGE: &str = "Approve, but skip the cache";

fn answers(instructions: &str) -> Does {
    Does::Answer {
        instructions: instructions.to_owned(),
        outcomes: Vec::new(),
    }
}

/// Two answers, the second of them approved, and then the work.
fn a_plan_first() -> Pipeline {
    pipeline(vec![
        ("look", answers("Read how a refund is made.")),
        ("plan", answers("Say how you will do it.")),
        ("agreed", Does::Approval),
        ("build", work("Do it as the plan says.")),
        ("checks", required()),
    ])
}

/// An answer and nothing after it.
fn research() -> Pipeline {
    pipeline(vec![("research", answers("Say why refunds are slow."))])
}

/// An answer, and a person who approves it as the last step.
fn approved_research() -> Pipeline {
    pipeline(vec![
        ("research", answers("Say why refunds are slow.")),
        ("agreed", Does::Approval),
    ])
}

/// A run of `pipeline` within `limits` whose tree is ready.
fn begun(pipeline: Pipeline, limits: Limits) -> Run {
    walk(new_run(limits).following(pipeline), [prepared()])
}

/// A run without a fix round that comes to its approval.
fn at_its_approval() -> Run {
    let run = begun(a_plan_first(), limits(Duration::HOUR, 0, None));
    walk(run, [explained("The rules are in src."), explained(PLAN)])
}

fn explained(text: &str) -> Step {
    Step::Explained {
        text: text.to_owned(),
        outcome: None,
        said: None,
    }
}

/// An answer during which the person who runs the work said something.
fn explained_while_told() -> Step {
    Step::Explained {
        text: PLAN.to_owned(),
        outcome: None,
        said: Some(Box::new(meanwhile())),
    }
}

fn meanwhile() -> SaidToRun {
    said("w-1", "Keep the old button.")
}

fn says(words: &str) -> Step {
    Step::Answered(words.to_owned())
}

/// The answer number `number` of the step `step`, as a run keeps it.
fn kept(step: &str, number: u32, text: &str, verdict: Option<Verdict>) -> StepAnswer {
    StepAnswer {
        step: PipelineName::parse(step).unwrap(),
        number,
        text: text.to_owned(),
        outcome: None,
        verdict,
    }
}

/// The question whether what the step `step` says is approved.
fn approval_of(step: &str) -> State {
    State::WaitingForAnswer(Questions::approval(&PipelineName::parse(step).unwrap()))
}

#[test]
fn a_run_answers_is_approved_and_then_begins_its_work_with_the_whole_item() {
    let mut run = new_run(limits(Duration::HOUR, 1, None)).following(a_plan_first());
    for (step, state, stands, instructions) in [
        (
            prepared(),
            State::Implementing(Assignment::Item),
            "look",
            Some("Read how a refund is made."),
        ),
        (
            explained("The rules are in src."),
            State::Implementing(Assignment::NextStep),
            "plan",
            Some("Say how you will do it."),
        ),
        (explained(PLAN), approval_of("plan"), "agreed", None),
        (
            says("1. Approve"),
            State::Implementing(Assignment::Item),
            "build",
            Some("Do it as the plan says."),
        ),
        (Step::Implemented, State::Checking, "checks", None),
        (
            failed(),
            State::Implementing(Assignment::FailedChecks),
            "build",
            Some("Do it as the plan says."),
        ),
    ] {
        run = walk(run, [step]);
        assert_eq!((run.state(), stands_on(&run)), (&state, Some(stands)));
        assert_eq!(run.given().instructions, instructions);
        assert_eq!(run.waits_for_approval(), stands == "agreed");
    }
    let run = walk(run, [Step::Implemented, passed()]);
    assert_eq!(*run.state(), State::Publishing);
    // Nobody but the agent reads an answer that more work follows at once.
    let approved = kept("plan", 1, PLAN, Some(Verdict::Approved));
    assert_eq!(run.step_answers(), [approved]);
}

#[test]
fn work_after_an_answer_nobody_approves_begins_with_the_whole_item_too() {
    let plan = pipeline(vec![
        ("plan", answers("Say how.")),
        ("build", Does::Work { instructions: None }),
        ("checks", required()),
    ]);
    let run = begun(plan, limits(Duration::HOUR, 0, None));
    let run = walk(run, [explained(PLAN)]);
    assert_eq!(
        (run.state(), stands_on(&run)),
        (&State::Implementing(Assignment::Item), Some("build"))
    );
    assert_eq!(run.step_answers(), []);
}

#[test]
fn a_run_without_work_is_over_once_it_answered_whatever_that_took() {
    let budget = || limits(Duration::HOUR, 0, Some(money(100)));
    let all_of_it = Spent::agent(NOTHING, Some(money(100)), None);
    let answered = begun(research(), budget())
        .after(explained(PLAN), all_of_it)
        .unwrap();
    let asks = begun(approved_research(), budget())
        .after(explained(PLAN), all_of_it)
        .unwrap();
    assert_eq!(*asks.state(), approval_of("research"));
    let approved = walk(asks, [says("Approve")]);

    for (run, verdict) in [(answered, None), (approved, Some(Verdict::Approved))] {
        assert_eq!(*run.state(), State::Answered);
        assert_eq!(run.state().name(), "answered");
        assert!(run.state().plain().is_over() && !run.state().is_open());
        assert_eq!((stands_on(&run), run.failure()), (None, None));
        assert_eq!(run.step_answers(), [kept("research", 1, PLAN, verdict)]);
        assert!(run.after(Step::Stopped, Spent::default()).is_err());
    }
}

#[test]
fn an_approval_with_no_limits_left_begins_no_work() {
    let budget = limits(Duration::HOUR, 0, Some(money(100)));
    let run = walk(begun(a_plan_first(), budget), [explained("In src.")]);
    let asks = run
        .after(
            explained(PLAN),
            Spent::agent(NOTHING, Some(money(100)), None),
        )
        .unwrap();
    assert_eq!(*asks.state(), approval_of("plan"));
    assert_eq!(
        *walk(asks, [says("Approve")]).state(),
        State::Failed(Failure::Limit(Limit::Budget))
    );
}

#[test]
fn what_a_person_would_have_changed_goes_back_to_the_answer_and_is_asked_about_anew_each_time() {
    let mut run = at_its_approval();
    assert_eq!(run.asked(), 1);
    for (number, words) in [(1, CHANGE), (2, "Name the files.")] {
        let back = walk(run, [says(words)]);
        assert_eq!(
            (back.state(), stands_on(&back)),
            (&State::Implementing(Assignment::Changes), Some("plan"))
        );
        assert_eq!(back.fixes(), 0);
        let refused = Verdict::ToChange(words.to_owned());
        assert_eq!(
            back.step_answers(),
            [kept("plan", number, PLAN, Some(refused))]
        );

        run = walk(back, [explained(PLAN)]);
        assert_eq!(*run.state(), approval_of("plan"));
        assert_eq!(run.asked(), number + 1);
        assert_eq!(run.step_answers(), [kept("plan", number + 1, PLAN, None)]);
    }
}

#[test]
fn only_what_the_agent_asked_itself_is_a_clarification_and_not_what_a_person_said_of_its_answer() {
    let looking = begun(a_plan_first(), limits(Duration::HOUR, 0, None));
    let asks = walk(looking, [explained("In src."), asked()]);
    assert!(!asks.waits_for_approval());
    let run = walk(asks, [answered()]);
    assert_eq!(
        (run.state(), stands_on(&run)),
        (&State::Implementing(Assignment::Answers), Some("plan"))
    );
    let run = walk(run, [explained(PLAN), says(CHANGE)]);
    assert_eq!(run.exchange(), None);
    let run = walk(run, [explained(PLAN), says("a)")]);
    assert_eq!(run.exchange(), None);
    let run = walk(run, [Step::Implemented]);
    let clarified = [Exchange {
        questions: questions(),
        answer: "No fee: skip it.".to_owned(),
    }];
    assert_eq!(run.clarifications(), clarified);
    assert_eq!(run.asked(), 3, "one question and two approvals");
}

#[test]
fn words_said_during_an_answer_are_worked_on_before_a_person_reads_it_while_an_agent_can_start() {
    let budget = || limits(Duration::HOUR, 0, Some(money(100)));
    let cost = |micros| Spent::agent(NOTHING, Some(money(micros)), None);
    for (pipeline, without) in [
        (approved_research(), approval_of("research")),
        (research(), State::Answered),
    ] {
        let run = begun(pipeline, budget());
        let again = run.after(explained_while_told(), cost(99)).unwrap();
        assert_eq!(
            (again.state(), stands_on(&again)),
            (&State::Implementing(Assignment::Words), Some("research"))
        );
        assert_eq!((again.told(), again.asked()), (&[meanwhile()][..], 0));
        assert_eq!(again.step_answers(), [], "nobody was given it to read");
        let done = walk(again, [explained(PLAN)]);
        assert_eq!(*done.state(), without);
        assert_eq!((done.told(), done.heard()), (&[][..], &[meanwhile()][..]));
        assert_eq!(done.step_answers(), [kept("research", 1, PLAN, None)]);

        let stands = run.after(explained_while_told(), cost(100)).unwrap();
        assert_eq!(*stands.state(), without);
        assert_eq!(stands.told(), [meanwhile()]);
        assert_eq!(stands.step_answers(), [kept("research", 1, PLAN, None)]);
    }
}

#[test]
fn words_said_during_an_answer_that_an_agent_goes_on_from_are_told_with_the_next_step() {
    let run = begun(a_plan_first(), limits(Duration::HOUR, 0, None));
    let run = walk(run, [explained_while_told()]);
    assert_eq!(
        (run.state(), stands_on(&run)),
        (&State::Implementing(Assignment::NextStep), Some("plan"))
    );
    assert_eq!(run.told(), [meanwhile()]);
}

#[test]
fn an_answer_that_says_nothing_is_a_cut_and_the_next_work_starts_with_none() {
    let blank = || Step::Explained {
        text: " \n".to_owned(),
        outcome: None,
        said: Some(Box::new(meanwhile())),
    };
    let plan = pipeline(vec![
        ("plan", answers("Say how.")),
        ("build", work("Do it.")),
        ("checks", required()),
    ]);
    let run = begun(plan, limits(Duration::HOUR, 0, None));
    let twice = walk(run, [Step::CutOff, blank()]);
    assert_eq!(
        (twice.state(), stands_on(&twice), twice.cuts()),
        (&State::Implementing(Assignment::Item), Some("plan"), 2)
    );
    assert_eq!(twice.told(), [meanwhile()]);
    let gone = walk(twice.clone(), [explained(""), explained("")]);
    assert_eq!(*gone.state(), State::Failed(Failure::AgentFailed));

    let next = walk(twice, [explained(PLAN)]);
    assert_eq!(
        (next.state(), stands_on(&next), next.cuts()),
        (&State::Implementing(Assignment::Item), Some("build"), 0)
    );
}

#[test]
fn a_step_that_answers_changes_no_work_and_one_that_works_ends_with_no_answer() {
    let answering = begun(a_plan_first(), limits(Duration::HOUR, 0, None));
    let working = walk(at_its_approval(), [says("Approve")]);
    for (run, step) in [(answering, Step::Implemented), (working, explained(PLAN))] {
        assert!(run.after(step, Spent::default()).is_err());
    }
}

#[test]
fn a_run_that_waits_for_approval_is_read_back_as_it_was_written() {
    let asks = at_its_approval();
    let back = walk(asks.clone(), [says(CHANGE)]);
    let again = walk(back.clone(), [explained(PLAN)]);
    for run in [&asks, &back, &again] {
        let written = serde_json::to_string(run).unwrap();
        assert_eq!(serde_json::from_str::<Run>(&written).unwrap(), *run);
    }
    let answer = |run: &Run| serde_json::to_value(run).unwrap()["step_answers"].clone();
    assert_eq!(
        answer(&asks),
        json!([{ "step": "plan", "number": 1, "text": PLAN }])
    );
    assert_eq!(answer(&back)[0]["verdict"], json!({ "to_change": CHANGE }));
}
