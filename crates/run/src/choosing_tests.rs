//! A pipeline whose answers choose what follows them.

use serde_json::{Value, json};

use yw_domain::run::pipeline::StepOutcome;

use super::*;

/// An answer that comes to `bug` or to `question`, with `more` steps after it.
fn triage(more: &[Value]) -> Value {
    let first = json!({
        "name": "triage", "does": "answer", "instructions": "Say what it is.",
        "outcomes": ["bug", "question"],
    });
    let steps = [&[first], more].concat();
    json!({ "name": "sorted", "title": "Sorted first", "steps": steps })
}

/// `step` taken only when the triage comes to `outcome`.
fn when(outcome: &str, mut step: Value) -> Value {
    step["when"] = json!({ "triage": [outcome] });
    step
}

fn step(name: &str, does: &str) -> Value {
    json!({ "name": name, "does": does })
}

fn answer(name: &str) -> Value {
    json!({ "name": name, "does": "answer", "instructions": "Say how." })
}

/// A bug is mended, checked and reviewed; a question is answered.
fn sorted() -> Value {
    triage(&[
        when("question", answer("reply")),
        when("bug", step("fix", "work")),
        when("bug", step("checks", "checks")),
        when("bug", step("review", "review")),
    ])
}

fn read(description: &Value) -> Result<Pipeline, String> {
    serde_json::from_value(description.clone()).map_err(|error| error.to_string())
}

fn begun(description: &Value, steps: impl IntoIterator<Item = Step>) -> Run {
    let run = new_run(limits(Duration::HOUR, 1, None)).following(read(description).unwrap());
    walk(walk(run, [prepared()]), steps)
}

fn came_to(outcome: &str) -> Step {
    Step::Explained {
        text: format!("It is a {outcome}."),
        outcome: StepOutcome::parse(outcome).ok(),
        said: None,
    }
}

#[test]
fn a_choice_is_refused_when_it_cannot_be_made_or_leads_past_a_judge_or_a_person() {
    let with = |mut step: Value, field: &str, value: Value| {
        step[field] = value;
        step
    };
    let fix = || when("bug", step("fix", "work"));
    let checks = || when("bug", step("checks", "checks"));
    let many: Vec<Value> = (0..3)
        .map(|n| {
            with(
                answer(&format!("a{n}")),
                "outcomes",
                json!(["a", "b", "c", "d"]),
            )
        })
        .collect();
    for (description, rule) in [
        (
            triage(&[fix()]),
            "step 'fix': a step of checks comes right after each step that does work, when 'triage' \
             comes to 'bug'",
        ),
        (
            triage(&[fix(), when("question", step("checks", "checks"))]),
            "step 'fix': a step of checks",
        ),
        (
            triage(&[fix(), step("checks", "checks")]),
            "no step before it does any, when 'triage' comes to 'question'",
        ),
        (
            triage(&[
                when("question", answer("plan")),
                when("question", step("agreed", "approval")),
                step("fix", "work"),
                step("checks", "checks"),
            ]),
            "step 'agreed': the agent could pass this approval by, as no step asks for one when \
             'triage' comes to 'bug'",
        ),
        (
            triage(&[with(fix(), "when", json!({ "later": ["bug"] })), checks()]),
            "step 'fix': when names 'later', and no step before it has that name",
        ),
        (
            triage(&[with(fix(), "when", json!({ "fix": ["bug"] })), checks()]),
            "no step before it has that name",
        ),
        (
            triage(&[when("feature", step("fix", "work")), checks()]),
            "step 'fix': when names 'feature', which is no outcome of 'triage'",
        ),
        (
            triage(&[with(fix(), "when", json!({ "triage": [] })), checks()]),
            "step 'fix': when names no outcome of 'triage'",
        ),
        (
            triage(&[
                when(
                    "bug",
                    with(answer("size"), "outcomes", json!(["small", "large"])),
                ),
                with(
                    answer("reply"),
                    "when",
                    json!({ "triage": ["question"], "size": ["small"] }),
                ),
            ]),
            "step 'reply': no outcomes lead to it",
        ),
        (
            triage(&[with(fix(), "outcomes", json!(["done", "not"])), checks()]),
            "step 'fix': only a step that answers has outcomes, or a decision",
        ),
        (
            triage(&[with(answer("reply"), "outcomes", json!(["one"]))]),
            "step 'reply': outcomes are 2 to 6, each unlike the others",
        ),
        (
            triage(&[with(answer("reply"), "outcomes", json!(["one", "one"]))]),
            "step 'reply': outcomes are 2 to 6",
        ),
        (
            triage(&[with(answer("reply"), "outcomes", json!([]))]),
            "step 'reply': outcomes are 2 to 6",
        ),
        (
            triage(&[with(answer("reply"), "outcomes", json!(["Yes", "no"]))]),
            "an outcome of a step is 1 to 40 lowercase letters",
        ),
        (triage(&many), "more than 64 ways"),
    ] {
        let told = read(&description).expect_err(&description.to_string());
        assert!(told.contains(rule), "{told}");
    }
}

#[test]
fn a_choice_is_kept_as_it_is_written_and_needs_the_rules_that_know_it() {
    for description in [
        sorted(),
        // As many ways as there can be, and an approval on every one that works.
        triage(&[
            when("bug", answer("plan")),
            when("bug", step("agreed", "approval")),
            when("bug", step("fix", "work")),
            when("bug", step("checks", "checks")),
        ]),
    ] {
        let pipeline = read(&description).unwrap();
        assert_eq!(serde_json::to_value(&pipeline).unwrap(), description);
        assert_eq!(pipeline.contract(), 2);
    }
    assert_eq!(a_test_first().contract(), 1);
    assert!(read(&sorted()).unwrap().may_go_unreviewed());
    assert!(!a_test_first().may_go_unreviewed());
}

#[test]
fn a_run_takes_only_the_steps_that_its_answer_leads_to() {
    let run = begun(&sorted(), []);
    assert!(run.may_work() && run.may_be_reviewed(), "nobody knows yet");

    let question = walk(run.clone(), [came_to("question")]);
    assert_eq!(stands_on(&question), Some("reply"));
    assert!(!question.may_work() && !question.may_be_reviewed());
    let reply = Step::Explained {
        text: "It is meant so.".to_owned(),
        outcome: None,
        said: None,
    };
    let over = walk(question, [reply]);
    assert_eq!(*over.state(), State::Answered);
    let read: Vec<&str> = over
        .step_answers()
        .iter()
        .map(|one| one.step.as_str())
        .collect();
    assert_eq!(
        read,
        ["reply"],
        "what it was sorted into is for the agent alone"
    );

    let bug = walk(run, [came_to("bug")]);
    assert_eq!(*bug.state(), State::Implementing(Assignment::Item));
    for (steps, stands) in [
        (vec![], "fix"),
        (vec![Step::Implemented], "checks"),
        (vec![Step::Implemented, failed()], "fix"),
        (vec![Step::Implemented, passed()], "review"),
    ] {
        let run = walk(bug.clone(), steps);
        assert_eq!(stands_on(&run), Some(stands));
        let text = serde_json::to_string(&run).unwrap();
        assert_eq!(serde_json::from_str::<Run>(&text).unwrap(), run);
    }
    let done = walk(bug, [Step::Implemented, passed(), approved()]);
    assert_eq!(*done.state(), State::Publishing);
}

#[test]
fn a_person_reads_the_answer_that_nothing_follows() {
    let description = triage(&[
        when("bug", step("fix", "work")),
        when("bug", step("checks", "checks")),
    ]);
    for (outcome, state, read) in [
        ("question", State::Answered, 1),
        ("bug", State::Implementing(Assignment::Item), 0),
    ] {
        let run = begun(&description, [came_to(outcome)]);
        assert_eq!((run.state(), run.step_answers().len()), (&state, read));
    }
}

#[test]
fn an_answer_that_comes_to_nothing_the_step_names_is_asked_for_again_and_ends_the_run_at_last() {
    for other in ["feature", "No such word"] {
        let run = begun(&sorted(), [came_to(other)]);
        assert_eq!(stands_on(&run), Some("triage"), "{other}");
        assert!(run.was_cut_off(), "{other}");
        assert!(run.is_left_unanswered_by(&came_to(other)));
        assert_eq!(stands_on(&walk(run, [came_to("bug")])), Some("fix"));
    }
    let many = usize::try_from(Run::MOST_CUTS).unwrap() + 1;
    let run = begun(&sorted(), vec![came_to("feature"); many]);
    assert!(matches!(run.state(), State::Failed(_)), "{:?}", run.state());
}

#[test]
fn an_agent_is_told_the_outcomes_of_its_step_and_of_no_other() {
    let told = |run: &Run| {
        let State::Implementing(assignment) = run.state() else {
            panic!("{:?}", run.state());
        };
        implementer_prompt(&item(), *assignment, &[], run.given())
    };
    let run = begun(&sorted(), []);
    let prompt = told(&run);
    assert!(
        prompt.contains("one of these words: `bug`, `question`."),
        "{prompt}"
    );
    let again = after_a_cut_in_words(&prompt, run.given().outcomes);
    assert!(again.contains("or `outcome` was not one of the words `bug`, `question`."));
    let reply = told(&walk(run, [came_to("question")]));
    assert!(!reply.contains("`outcome`"), "{reply}");
}
