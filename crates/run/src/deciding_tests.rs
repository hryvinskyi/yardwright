//! A pipeline whose person decides what follows, and whose judges have attempts of their own or files that
//! they are for.

use serde_json::{Value, json};

use super::*;

fn step(name: &str, does: &str) -> Value {
    json!({ "name": name, "does": does })
}

fn with(mut step: Value, field: &str, value: Value) -> Value {
    step[field] = value;
    step
}

fn answer(name: &str) -> Value {
    json!({ "name": name, "does": "answer", "instructions": "Say how." })
}

/// Asks its person whether the answer before it is `"mend"`ed or only told.
fn decide(name: &str) -> Value {
    json!({
        "name": name, "does": "decision", "question": "Mend it now?", "outcomes": ["mend", "tell"],
    })
}

/// `step` taken only when `named` comes to `outcome`.
fn when(named: &str, outcome: &str, step: Value) -> Value {
    with(step, "when", json!({ named: [outcome] }))
}

fn described(steps: &[Value]) -> Value {
    json!({ "name": "decided", "title": "You decide", "steps": steps })
}

/// What is found is mended after the person said so, and is told otherwise.
fn mend_or_tell() -> Value {
    described(&[
        answer("look"),
        decide("way"),
        when("way", "mend", step("fix", "work")),
        when("way", "mend", step("checks", "checks")),
    ])
}

fn style(files: &[&str]) -> Value {
    let run = json!([{ "name": "style", "command": "make style" }]);
    let style = with(step("style", "checks"), "run", run);
    with(
        with(style, "expect", json!("pass")),
        "when_changed",
        json!(files),
    )
}

fn read(description: &Value) -> Result<Pipeline, String> {
    serde_json::from_value(description.clone()).map_err(|error| error.to_string())
}

fn begun(description: &Value, rounds: u32, steps: impl IntoIterator<Item = Step>) -> Run {
    let run = new_run(limits(Duration::HOUR, rounds, None)).following(read(description).unwrap());
    walk(walk(run, [prepared()]), steps)
}

fn says(text: &str) -> Step {
    Step::Explained {
        text: text.to_owned(),
        outcome: None,
        said: None,
    }
}

fn answers(words: &str) -> Step {
    Step::Answered(words.to_owned())
}

fn prompt(run: &Run) -> String {
    let State::Implementing(assignment) = run.state() else {
        panic!("{:?}", run.state());
    };
    implementer_prompt(&item(), *assignment, &[], run.given())
}

#[test]
fn what_nobody_could_decide_or_judge_is_refused() {
    let work = || [step("fix", "work"), step("checks", "checks")];
    let after_an_answer = |one: Value| described(&[&[answer("look"), one][..], &work()].concat());
    let after_work = |one: Value| described(&[&work()[..], &[one]].concat());
    let outcomes = |outcomes: Value| after_an_answer(with(decide("way"), "outcomes", outcomes));
    for (description, rule) in [
        (
            outcomes(json!(["mend"])),
            "step 'way': a decision has 2 to 4 outcomes",
        ),
        (
            outcomes(json!(["v", "w", "x", "y", "z"])),
            "a decision has 2 to 4 outcomes",
        ),
        (outcomes(json!(["mend", "mend"])), "each unlike the others"),
        (
            outcomes(json!(["b", "mend"])),
            "the letter that another is chosen by",
        ),
        (
            after_an_answer(step("way", "decision")),
            "step 'way': a decision has a question, one line of 1 to 200 characters",
        ),
        (
            after_an_answer(with(decide("way"), "question", json!("So\nor so?"))),
            "a decision has a question",
        ),
        (
            after_an_answer(with(answer("more"), "question", json!("So?"))),
            "step 'more': only a decision has a question",
        ),
        (
            after_work(decide("way")),
            "step 'way': a decision stands after an answer and before the first step that does work",
        ),
        (
            described(&[decide("way")]),
            "step 'way': a pipeline begins with a step that",
        ),
        (
            described(&[
                with(step("fix", "work"), "attempts", json!(2)),
                step("checks", "checks"),
            ]),
            "step 'fix': only a step of checks or a review has attempts",
        ),
        (
            after_work(with(style(&["web/**"]), "attempts", json!(0))),
            "step 'style': attempts are 1 to 10",
        ),
        (
            after_work(with(step("review", "review"), "attempts", json!(11))),
            "attempts are 1 to 10",
        ),
        (
            after_work(with(
                step("again", "checks"),
                "when_changed",
                json!(["web/**"]),
            )),
            "step 'again': when_changed stands beside run",
        ),
        (
            after_work(style(&[])),
            "step 'style': when_changed names 1 to 20 patterns",
        ),
        (
            after_work(style(&["web/**"; 21])),
            "step 'style': when_changed names 1 to 20 patterns",
        ),
        (
            after_work(style(&["/web"])),
            "step 'style': when_changed '/web': a path glob is relative",
        ),
        (
            described(&[
                with(step("test", "work"), "instructions", json!("Write a test.")),
                style(&["web/**"]),
                with(step("fix", "work"), "instructions", json!("Mend it.")),
                step("checks", "checks"),
            ]),
            "step 'style': the first checks after work always run",
        ),
    ] {
        let told = read(&description).expect_err(&description.to_string());
        assert!(told.contains(rule), "{told}");
    }
}

#[test]
fn only_a_decision_of_the_person_leads_past_an_approval() {
    let sorted = || with(answer("triage"), "outcomes", json!(["bug", "wish"]));
    let plan = |named: &str, outcome: &str| {
        [
            when(named, outcome, answer("plan")),
            when(named, outcome, step("agreed", "approval")),
        ]
    };
    let work = [step("fix", "work"), step("checks", "checks")];
    let decided = [
        &[answer("look"), decide("way")],
        &plan("way", "mend")[..],
        &work,
    ]
    .concat();
    assert!(read(&described(&decided)).is_ok());

    // The same decision is made on either way, so what the agent said is all that tells them apart.
    let by_the_agent = [
        &[sorted(), decide("way")],
        &plan("triage", "bug")[..],
        &work,
    ]
    .concat();
    let told = read(&described(&by_the_agent)).unwrap_err();
    assert!(
        told.contains(
            "step 'agreed': the agent could pass this approval by, as no step asks for one \
                       when 'triage' comes to 'wish' and 'way' comes to 'mend'"
        ),
        "{told}"
    );
}

#[test]
fn what_is_new_is_kept_as_it_is_written_and_needs_the_rules_that_know_it() {
    let judged = |one: Value| described(&[step("fix", "work"), step("checks", "checks"), one]);
    for description in [
        mend_or_tell(),
        judged(style(&["web/**", "*.css"])),
        judged(with(step("review", "review"), "attempts", json!(2))),
    ] {
        let pipeline = read(&description).unwrap();
        assert_eq!(serde_json::to_value(&pipeline).unwrap(), description);
        assert_eq!(pipeline.contract(), 2);
    }
}

#[test]
fn a_person_decides_with_a_word_alone_and_anything_more_goes_back_to_the_answer() {
    let asked = begun(&mend_or_tell(), 0, [says("The cache is stale.")]);
    let State::WaitingForAnswer(questions) = asked.state() else {
        panic!("{:?}", asked.state());
    };
    let [question] = questions.all() else {
        panic!("{questions}");
    };
    assert_eq!(
        question.text(),
        "Mend it now? The answer of step `look` is a note on this item."
    );
    assert_eq!(question.choices(), ["mend", "tell"]);
    assert!(asked.asks_about_its_answer() && !asked.waits_for_approval());
    assert_eq!(
        asked.step_answers().len(),
        1,
        "a person reads what they decide upon"
    );

    for (words, state) in [
        ("mend", State::Implementing(Assignment::Item)),
        ("1. A", State::Implementing(Assignment::Item)),
        ("tell", State::Answered),
    ] {
        assert_eq!(
            *walk(asked.clone(), [answers(words)]).state(),
            state,
            "{words}"
        );
    }
    let changed = walk(asked, [answers("mend, but leave the cache")]);
    assert_eq!(*changed.state(), State::Implementing(Assignment::Changes));
    assert_eq!((stands_on(&changed), changed.fixes()), (Some("look"), 0));
    assert!(prompt(&changed).contains("mend, but leave the cache"));
    let again = walk(changed, [says("The cache stays."), answers("mend")]);
    assert_eq!(stands_on(&again), Some("fix"));
    let written = serde_json::to_string(&again).unwrap();
    assert_eq!(serde_json::from_str::<Run>(&written).unwrap(), again);
}

#[test]
fn a_decision_about_an_answer_that_is_given_anew_is_asked_for_again() {
    let second = json!({
        "name": "size", "does": "decision", "question": "How much?", "outcomes": ["small", "large"],
    });
    let description = described(&[
        answer("look"),
        decide("way"),
        second,
        when("way", "mend", step("fix", "work")),
        when("way", "mend", step("checks", "checks")),
    ]);
    let run = begun(
        &description,
        0,
        [
            says("Stale."),
            answers("mend"),
            answers("Look at the other file too."),
        ],
    );
    assert_eq!(stands_on(&run), Some("look"));
    let run = walk(run, [says("Both are stale.")]);
    assert_eq!(stands_on(&run), Some("way"));
    let run = walk(run, [answers("tell"), answers("small")]);
    assert_eq!(
        *run.state(),
        State::Answered,
        "what was decided first counts no longer"
    );
}

#[test]
fn whoever_works_on_or_reviews_what_was_decided_is_told_of_it() {
    let run = begun(&mend_or_tell(), 0, [says("Stale."), answers("mend")]);
    let told = "was asked: Mend it now? They chose `mend`.";
    assert!(prompt(&run).contains(told), "{}", prompt(&run));
    let mut anew = run.clone();
    anew.wish_is_done(GoesOnIn::NewSession);
    assert_eq!(prompt(&anew).matches(told).count(), 1, "{}", prompt(&anew));
    let Step::Checked(checks) = passed() else {
        unreachable!("checks that passed");
    };
    let review = reviewer_prompt(&item(), "+ a\n", &checks, run.asked_for(), "", None);
    assert!(review.contains("chose `mend`"), "{review}");
    assert!(review.contains("Mend it now?"), "{review}");
}

#[test]
fn a_judge_ends_the_run_with_the_last_of_its_attempts_and_counts_no_other_refusal() {
    let description = described(&[
        step("fix", "work"),
        step("checks", "checks"),
        with(step("review", "review"), "attempts", json!(2)),
    ]);
    let reviewed = || [Step::Implemented, passed(), sent_back()];
    let once = begun(
        &description,
        9,
        [&[Step::Implemented, failed()][..], &reviewed()].concat(),
    );
    assert_eq!(*once.state(), State::Implementing(Assignment::Findings));
    let written = serde_json::to_string(&once).unwrap();
    let once = serde_json::from_str(&written).unwrap();
    let twice = walk(once, reviewed());
    let Some(Failure::NoAttemptsLeft(step)) = twice.failure() else {
        panic!("{:?}", twice.state());
    };
    assert_eq!(step.as_str(), "review");

    let without_rounds = begun(&description, 0, reviewed());
    assert_eq!(without_rounds.failure(), Some(&Failure::NoRoundsLeft));
}

#[test]
fn commands_for_some_files_are_passed_over_when_none_of_these_changed_and_no_other_judge_is() {
    let description = described(&[
        step("fix", "work"),
        step("checks", "checks"),
        style(&["web/**", "*.css"]),
        step("review", "review"),
    ]);
    let at_the_checks = begun(&description, 0, [Step::Implemented]);
    assert!(
        at_the_checks
            .after(Step::NothingToCheck, Spent::default())
            .is_err()
    );
    let at_the_style = walk(at_the_checks, [passed()]);
    let run = walk(at_the_style.clone(), [Step::NothingToCheck]);
    assert_eq!(stands_on(&run), Some("review"));
    assert_eq!(run.last_checks(), at_the_style.last_checks());

    let style = at_the_style.step_now().unwrap();
    for (changed, is_for) in [
        (&["src/main.rs", "web/src/page.js"][..], true),
        (&["page.css"], true),
        (&["src/web/page.js", "src/page.css"], false),
        (&[], false),
        // No path of a repository: nobody can say what it is not.
        (&["../web"], true),
    ] {
        let changed: Vec<String> = changed.iter().map(ToString::to_string).collect();
        assert_eq!(style.is_for(&changed), is_for, "{changed:?}");
    }
}
