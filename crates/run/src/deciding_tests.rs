//! A pipeline whose person decides what follows, and whose judges have attempts of their own or files that
//! they are for.

use serde_json::{Value, json};

use yw_domain::run::pipeline::StepOutcome;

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

/// `step` done at the same time as the one before it.
fn beside(step: Value) -> Value {
    with(step, "beside", json!(true))
}

fn read(description: &Value) -> Result<Pipeline, String> {
    serde_json::from_value(description.clone()).map_err(|error| error.to_string())
}

/// The review goes on while the style is looked at, which may refuse the work twice.
fn reviewed_beside_style() -> Value {
    let style = with(style(&["web/**"]), "attempts", json!(2));
    described(&[
        step("fix", "work"),
        step("checks", "checks"),
        style,
        beside(step("review", "review")),
    ])
}

/// What the style said of the work at the commit `at`.
fn style_said(passed: bool, at: &str) -> JudgedBeside {
    let Step::Checked(checks) = checked(&[passed]) else {
        unreachable!("checks that ran");
    };
    JudgedBeside {
        step: PipelineName::parse("style").unwrap(),
        commit: sha(at),
        checks,
        expect: Expect::Pass,
    }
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
            after_an_answer(with(decide("way"), "question", json!("So\u{2028}or so?"))),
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
        (
            after_work(beside(step("review", "review"))),
            "step 'review': beside is for a review or",
        ),
        (
            after_work(beside(style(&["web/**"]))),
            "step 'style': beside is for a review or",
        ),
        (
            described(&[step("fix", "work"), beside(step("checks", "checks"))]),
            "step 'checks': beside is for a review or",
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
    // Either way asks for an approval that the other one does not.
    let each_its_own = [
        &[sorted()],
        &plan("triage", "bug")[..],
        &[
            when("triage", "wish", answer("weigh")),
            when("triage", "wish", step("weighed", "approval")),
        ],
        &work,
    ];
    assert!(read(&described(&each_its_own.concat())).is_ok());

    // The same decision is made on either way, so what the agent said is all that tells them apart.
    let by_the_agent = [
        &[sorted(), decide("way")],
        &plan("triage", "bug")[..],
        &work,
    ];
    // One approval is asked for on every way, and another one only where the agent leads to it.
    let one_of_two = [
        &[sorted(), step("heard", "approval")],
        &plan("triage", "bug")[..],
        &work,
    ];
    for (steps, past) in [
        (
            by_the_agent,
            "when 'triage' comes to 'wish' and 'way' comes to 'mend'",
        ),
        (one_of_two, "when 'triage' comes to 'wish'"),
    ] {
        let told = read(&described(&steps.concat())).unwrap_err();
        assert!(
            told.contains(&format!(
                "step 'agreed': the agent could pass this approval by, as the run does not come to it {past}"
            )),
            "{told}"
        );
    }
}

#[test]
fn what_the_first_rules_took_is_still_read() {
    let mut description = described(&[
        step("fix", "work"),
        step("checks", "checks"),
        with(
            step("style", "checks"),
            "run",
            json!([{"name": "one\u{2028}two", "command": "true"}]),
        ),
    ]);
    description["title"] = json!("Mend\u{2028}it");
    assert!(read(&description).is_ok(), "{:?}", read(&description));
}

#[test]
fn what_is_new_is_kept_as_it_is_written_and_needs_the_rules_that_know_it() {
    let judged = |one: Value| described(&[step("fix", "work"), step("checks", "checks"), one]);
    for description in [
        mend_or_tell(),
        judged(style(&["web/**", "*.css"])),
        judged(with(step("review", "review"), "attempts", json!(2))),
        reviewed_beside_style(),
        judged(with(
            with(step("style", "checks"), "expect", json!("pass")),
            "run",
            json!([{ "name": "style", "command": "make style", "on": "php" }]),
        )),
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

#[test]
fn a_run_goes_on_from_steps_beside_each_other_once_all_of_them_passed_the_work() {
    let mut judged = begun(&reviewed_beside_style(), 3, [Step::Implemented, passed()]);
    judged.record_checked_head(sha("abcdef0"));
    assert_eq!(judged.checked_head(), Some(&sha("abcdef0")));
    assert_eq!(*judged.state(), State::Reviewing);
    let beside: Vec<_> = judged
        .steps_beside()
        .iter()
        .map(|step| step.name.as_str())
        .collect();
    assert_eq!(beside, ["style"]);

    for (style, review, state, told) in [
        (true, approved(), State::Publishing, &[][..]),
        (
            false,
            approved(),
            State::Implementing(Assignment::FailedChecks),
            &["checks failed on your work"],
        ),
        (
            true,
            sent_back(),
            State::Implementing(Assignment::Findings),
            &["asks for changes"],
        ),
        (
            false,
            sent_back(),
            State::Implementing(Assignment::Findings),
            &["asks for changes", "checks failed on your work"],
        ),
    ] {
        let mut run = judged.clone();
        run.record_beside(style_said(style, "abcdef0"));
        let run = walk(run, [review]);
        assert_eq!(*run.state(), state);
        if !told.is_empty() {
            let prompt = prompt(&run);
            for part in ["asks for changes", "checks failed on your work"] {
                let times = usize::from(told.contains(&part));
                assert_eq!(prompt.matches(part).count(), times, "{part}: {prompt}");
            }
        }
    }

    let refused = |mut run: Run| {
        run.record_beside(style_said(false, "abcdef0"));
        walk(run, [approved()])
    };
    let once = walk(refused(judged), [Step::Implemented, passed()]);
    let style = style_said(true, "abcdef0").step;
    assert_eq!(once.judged_beside(&style, &sha("abcdef0")), None);
    let twice = refused(once);
    assert!(
        matches!(twice.failure(), Some(Failure::NoAttemptsLeft(step)) if step.as_str() == "style"),
        "{:?}",
        twice.state()
    );
}

#[test]
fn a_step_whose_neighbour_is_left_out_judges_alone() {
    let description = described(&[
        answer("look"),
        decide("way"),
        step("fix", "work"),
        step("checks", "checks"),
        when("way", "mend", style(&["web/**"])),
        beside(step("review", "review")),
    ]);
    let steps = [says("Stale."), answers("tell"), Step::Implemented, passed()];
    let run = begun(&description, 0, steps);
    assert_eq!(*run.state(), State::Reviewing);
    assert!(run.steps_beside().is_empty());
    assert_eq!(*walk(run, [approved()]).state(), State::Publishing);
}

#[test]
fn an_answer_that_is_given_anew_can_lead_to_work_again_whatever_it_came_to_before() {
    let sorted = with(answer("triage"), "outcomes", json!(["bug", "question"]));
    let description = described(&[
        sorted,
        when("triage", "question", step("agreed", "approval")),
        when("triage", "bug", step("fix", "work")),
        when("triage", "bug", step("checks", "checks")),
        when("triage", "bug", step("review", "review")),
    ]);
    let question = Step::Explained {
        text: "It is only a question.".to_owned(),
        outcome: StepOutcome::parse("question").ok(),
        said: None,
    };
    let asked = begun(&description, 0, [question]);
    assert!(!asked.may_work() && !asked.may_be_reviewed());
    let anew = walk(asked, [answers("No, it is a bug.")]);
    assert_eq!(stands_on(&anew), Some("triage"));
    assert!(anew.may_work() && anew.may_be_reviewed());
}

#[test]
fn a_run_without_work_in_an_open_pull_request_leaves_that_to_its_person() {
    let in_a_pull = Step::AssignedIn {
        place: Box::new(workplace()),
        pull: pr(),
    };
    let run = new_run(limits(Duration::HOUR, 0, None)).following(read(&mend_or_tell()).unwrap());
    let told = walk(
        run,
        [in_a_pull, prepared(), says("Stale."), answers("tell")],
    );
    assert_eq!(*told.state(), State::WaitingForPerson(pr()));
    assert!(!told.has_work_left() && told.unfinished().is_none());
    assert!(told.may_work(), "its branch is still one with work");
}

/// The checks prove another base, which is published then.
#[test]
fn an_answer_without_work_says_nothing_of_what_the_person_has_the_run_do_after_it() {
    let sorted = with(answer("sort"), "outcomes", json!(["mend", "tell"]));
    let sorted = described(&[
        sorted,
        when("sort", "mend", step("fix", "work")),
        when("sort", "mend", step("checks", "checks")),
    ]);
    let tells = Step::Explained {
        text: "Stale.".to_owned(),
        outcome: StepOutcome::parse("tell").ok(),
        said: None,
    };
    let decided = (mend_or_tell(), vec![says("Stale."), answers("tell")]);
    for (pipeline, tells) in [decided, (sorted, vec![tells])] {
        let in_a_pull = Step::AssignedIn {
            place: Box::new(workplace()),
            pull: pr(),
        };
        let run = new_run(limits(Duration::HOUR, 0, None)).following(read(&pipeline).unwrap());
        let told = walk(run, [vec![in_a_pull, prepared()], tells].concat());
        assert_eq!(*told.state(), State::WaitingForPerson(pr()));
        assert!(told.comes_to_an_answer());
        let brings = || taken_up_for(None, Some(Bringing::of_base(sha("abcdef1"))));
        for comes_in in [vec![Step::BroughtIn], vec![conflicts(), Step::BroughtIn]] {
            let judged = walk(told.clone(), [vec![brings()], comes_in].concat());
            assert_eq!(*judged.state(), State::Rechecking);
            assert_eq!(*walk(judged, [passed()]).state(), State::Publishing);
        }

        // More that is said of it is to be answered anew, and never was.
        let more = taken_up_for(Some(said("w-1", "Look again.")), None);
        let stopped = walk(told, [more, prepared(), Step::Stopped]);
        assert_eq!(*stopped.state(), State::WaitingForPerson(pr()));
        assert!(!stopped.comes_to_an_answer());
    }
}

#[test]
fn a_review_that_is_done_counts_also_when_it_took_the_last_of_the_budget() {
    let budget = money(1_000_000);
    let run = new_run(limits(Duration::HOUR, 0, Some(budget)))
        .following(read(&reviewed_beside_style()).unwrap());
    let mut judged = walk(run, [prepared(), Step::Implemented, passed()]);
    let at = sha("abcdef0");
    judged.record_checked_head(at.clone());
    assert!(judged.begins_an_agent());
    let Step::Reviewed(review) = approved() else {
        unreachable!("a review that approves");
    };
    let cost = Spent::agent(NOTHING, Some(budget), None);
    let done = judged.with_review_done(at, review, cost);
    let held_up = walk(done, [Step::HeldUp("no free port".to_owned())]);
    assert_eq!(*held_up.state(), State::Reviewing);
    assert!(!held_up.begins_an_agent());

    let mut run = held_up;
    run.go_on();
    run.record_beside(style_said(true, "abcdef0"));
    assert_eq!(*walk(run, [approved()]).state(), State::Publishing);
}
