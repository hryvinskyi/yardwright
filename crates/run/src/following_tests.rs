//! A run that follows a pipeline: where it stands, where its work goes back to and what it keeps.

use serde_json::json;

use yw_domain::run::pipeline::PipelineName;

use super::*;

#[path = "answering_tests.rs"]
mod answering_tests;

#[path = "choosing_tests.rs"]
mod choosing_tests;

#[path = "deciding_tests.rs"]
mod deciding_tests;

#[path = "last_work_tests.rs"]
mod last_work_tests;

#[path = "run/looking_over_tests.rs"]
mod looking_over_tests;

#[path = "step_prompt_tests.rs"]
mod step_prompt_tests;

fn command(name: &str) -> Vec<StepCommand> {
    vec![StepCommand {
        name: name.to_owned(),
        command: format!("make {name}"),
        on: None,
    }]
}

fn work(instructions: &str) -> Does {
    Does::Work {
        instructions: Some(instructions.to_owned()),
    }
}

fn required() -> Does {
    Does::Checks(Judges::Required)
}

fn own(name: &str, expect: Expect) -> Does {
    Does::Checks(Judges::Own {
        commands: command(name),
        expect,
        when_changed: Vec::new(),
    })
}

fn pipeline(steps: Vec<(&str, Does)>) -> Pipeline {
    let steps = steps
        .into_iter()
        .map(|(name, does)| PipelineStep::new(PipelineName::parse(name).unwrap(), does))
        .collect();
    let name = PipelineName::parse("bug").unwrap();
    Pipeline::new(name, "A failing test first".to_owned(), steps).unwrap()
}

/// Two steps of work, a judge of its own for the first, two judges for the last, and a review.
fn a_test_first() -> Pipeline {
    pipeline(vec![
        ("reproduce", work("Write one test that fails.")),
        ("red", own("new-test", Expect::Fail)),
        ("fix", work("Mend it so that the test passes.")),
        ("checks", required()),
        ("style", own("style", Expect::Pass)),
        ("review", Does::Review),
    ])
}

/// One step of work and the required checks: nobody reviews it.
fn unreviewed() -> Pipeline {
    pipeline(vec![("work", work("Do it.")), ("checks", required())])
}

/// A run of [`a_test_first`] after `steps`, with this many fix rounds.
fn following(rounds: u32, steps: impl IntoIterator<Item = Step>) -> Run {
    let run = new_run(limits(Duration::HOUR, rounds, None)).following(a_test_first());
    walk(run, steps)
}

fn passed() -> Step {
    checked(&[true])
}

fn failed() -> Step {
    checked(&[false])
}

fn to_red() -> Vec<Step> {
    vec![prepared(), Step::Implemented]
}

fn to_the_fix() -> Vec<Step> {
    [to_red(), vec![passed()]].concat()
}

fn to_the_last_checks() -> Vec<Step> {
    [to_the_fix(), vec![Step::Implemented]].concat()
}

fn to_the_review() -> Vec<Step> {
    [to_the_last_checks(), vec![passed(), passed()]].concat()
}

fn to_the_forge() -> Vec<Step> {
    [
        to_the_review(),
        vec![approved(), Step::Published(pr()), Step::AwaitsCi],
    ]
    .concat()
}

/// The name of the step a run stands on.
fn stands_on(run: &Run) -> Option<&str> {
    run.step_now().map(|step| step.name.as_str())
}

#[test]
fn a_run_does_the_steps_of_its_pipeline_in_order_and_passing_to_more_work_takes_no_round() {
    let steps = [
        (
            prepared(),
            State::Implementing(Assignment::Item),
            Some(("reproduce", 1)),
        ),
        (Step::Implemented, State::Checking, Some(("red", 2))),
        (
            passed(),
            State::Implementing(Assignment::NextStep),
            Some(("fix", 3)),
        ),
        (Step::Implemented, State::Checking, Some(("checks", 4))),
        (passed(), State::Checking, Some(("style", 5))),
        (passed(), State::Reviewing, Some(("review", 6))),
        (approved(), State::Publishing, None),
    ];
    let mut run = following(0, []);
    for (step, state, stands) in steps {
        run = walk(run, [step]);
        assert_eq!(*run.state(), state);
        let place = run.place_in_pipeline();
        let place = place.as_ref();
        assert_eq!(
            place.map(|place| (place.step().as_str(), place.number())),
            stands
        );
        assert_eq!(
            place.map(|place| (place.name().as_str(), place.of())),
            stands.map(|_| ("bug", 6))
        );
        assert_eq!(stands_on(&run), stands.map(|(name, _)| name));
    }
    assert_eq!(run.fixes(), 0);
}

#[test]
fn work_no_step_reviews_is_published_once_its_checks_pass_and_its_checked_commit_is_known() {
    let run = new_run(limits(Duration::HOUR, 0, None)).following(unreviewed());
    let mut run = walk(run, [prepared(), Step::Implemented, passed()]);
    assert_eq!(*run.state(), State::Publishing);
    assert!(!run.pipeline().has_review());
    run.record_checked_head(sha("cccc3333"));
    assert_eq!(run.checked_head(), Some(&sha("cccc3333")));
}

#[test]
fn work_goes_back_to_the_nearest_step_that_does_work_and_every_judge_after_it_judges_again() {
    let asks_at_the_fix = [to_the_fix(), vec![asked()]].concat();
    let taken_up = [
        to_the_forge(),
        vec![Step::Unanswered, taken_up_for(None, Some(base()))],
    ]
    .concat();
    // The steps to a place, what happens there, the work it leads to with the step that does it, the
    // fix rounds that took, and the judge that follows.
    for (steps, happens, assignment, step, rounds, judge) in [
        (
            to_red(),
            failed(),
            Assignment::FailedChecks,
            "reproduce",
            1,
            "red",
        ),
        (to_red(), told(), Assignment::Words, "reproduce", 0, "red"),
        (
            to_the_last_checks(),
            failed(),
            Assignment::FailedChecks,
            "fix",
            1,
            "checks",
        ),
        (
            to_the_last_checks(),
            told(),
            Assignment::Words,
            "fix",
            0,
            "checks",
        ),
        (
            to_the_review(),
            sent_back(),
            Assignment::Findings,
            "fix",
            1,
            "checks",
        ),
        (
            asks_at_the_fix,
            answered(),
            Assignment::Answers,
            "fix",
            0,
            "checks",
        ),
        (
            to_the_forge(),
            failed(),
            Assignment::RefusedOnForge,
            "fix",
            1,
            "checks",
        ),
        (
            to_the_forge(),
            told(),
            Assignment::Words,
            "fix",
            0,
            "checks",
        ),
        (
            taken_up,
            conflicts(),
            Assignment::Conflicts,
            "fix",
            0,
            "checks",
        ),
    ] {
        let back = walk(following(1, steps), [happens]);
        assert_eq!(*back.state(), State::Implementing(assignment), "{step}");
        assert_eq!(
            (stands_on(&back), back.fixes()),
            (Some(step), rounds),
            "{assignment:?}"
        );

        let done = if assignment == Assignment::Conflicts {
            Step::BroughtIn
        } else {
            Step::Implemented
        };
        let judged = walk(back, [done]);
        assert_eq!(*judged.state(), State::Checking, "{assignment:?}");
        assert_eq!(stands_on(&judged), Some(judge), "{assignment:?}");
    }
}

#[test]
fn work_as_it_was_on_another_commit_is_judged_again_from_the_first_judge_after_the_last_work() {
    let to_publishing = || [to_the_review(), vec![approved()]].concat();
    let base_moved = [
        to_the_forge(),
        vec![Step::Unanswered, taken_up_for(None, Some(base()))],
    ]
    .concat();
    let to_a_judge_of_its_own = || [to_the_last_checks(), vec![passed()]].concat();
    for (steps, happens) in [
        (to_a_judge_of_its_own(), Step::Recheck),
        (to_the_review(), Step::Recheck),
        (to_publishing(), rebased()),
        (base_moved, Step::BroughtIn),
    ] {
        let mut run = walk(following(0, steps), [happens]);
        assert_eq!(
            (run.state(), stands_on(&run)),
            (&State::Rechecking, Some("checks"))
        );
        for (step, state, stands) in [
            (passed(), State::Checking, Some("style")),
            (passed(), State::Reviewing, Some("review")),
            (approved(), State::Publishing, None),
        ] {
            run = walk(run, [step]);
            assert_eq!((run.state(), stands_on(&run)), (&state, stands));
        }
        assert_eq!(run.fixes(), 0);
    }
}

#[test]
fn work_that_is_not_the_last_is_never_judged_as_the_finished_work() {
    // Judging the finished work again would pass over the steps that are still to be done.
    for steps in [to_red(), to_the_last_checks()] {
        let judged = following(0, steps).after(Step::Recheck, Spent::default());
        assert!(judged.is_err());
    }
}

#[test]
fn what_the_commands_of_a_step_say_goes_to_the_agent_and_proves_nothing_of_the_commit() {
    let head = sha("cccc3333");
    let other = sha("dddd4444");
    let says = |name: &str, passed: bool| {
        Checks::new(vec![Check {
            name: name.to_owned(),
            expect: Expect::Pass,
            passed,
            output: String::new(),
            whole: None,
            by: None,
        }])
        .unwrap()
    };
    let mut run = following(2, to_the_fix());
    run.record_checked_head(other.clone());
    assert_eq!((run.checks(), run.checked_head()), (None, None));

    let mut run = walk(run, [Step::Implemented, Step::Checked(says("tests", true))]);
    run.record_checked_head(head.clone());
    assert_eq!(run.last_checks(), Some(&says("tests", true)));
    let mut judged = walk(run.clone(), [Step::Checked(says("style", true))]);
    judged.record_checked_head(other);
    let refused = walk(run, [Step::Checked(says("style", false))]);
    for (run, passed) in [(&judged, true), (&refused, false)] {
        assert_eq!(run.last_checks(), Some(&says("style", passed)));
        assert_eq!(run.given().checks, run.last_checks());
        assert_eq!(run.checks(), Some(&says("tests", true)));
        assert_eq!(run.checked_head(), Some(&head));
    }

    let changed = walk(refused, [Step::Implemented]);
    assert_eq!((changed.last_checks(), changed.checks()), (None, None));
    let on_the_forge = walk(
        judged,
        [
            approved(),
            Step::Published(pr()),
            Step::AwaitsCi,
            Step::Checked(says("forge", false)),
        ],
    );
    assert_eq!(on_the_forge.last_checks(), Some(&says("forge", false)));
}

#[test]
fn passing_to_the_next_work_is_held_to_the_budget() {
    let budget = limits(Duration::HOUR, 1, Some(money(100)));
    let run = walk(new_run(budget).following(a_test_first()), [prepared()])
        .after(
            Step::Implemented,
            Spent::agent(NOTHING, Some(money(100)), None),
        )
        .unwrap();
    assert_eq!(
        *walk(run, [passed()]).state(),
        State::Failed(Failure::Limit(Limit::Budget))
    );
}

#[test]
fn a_run_that_is_over_or_whose_pull_request_stands_is_on_no_step() {
    let left = vec![told(), Step::LeftAsItWas];
    for run in [
        following(1, [to_red(), vec![Step::Stopped]].concat()),
        following(1, [to_the_forge(), vec![told(), Step::Stopped]].concat()),
        following(1, [to_the_forge(), left].concat()),
    ] {
        assert_eq!((stands_on(&run), run.place_in_pipeline()), (None, None));
    }
}

#[test]
fn an_agent_is_given_the_instructions_of_the_next_step_and_asked_to_tell_the_whole_change() {
    let run = following(0, to_the_fix());
    let prompt = implementer_prompt(&item(), Assignment::NextStep, &[], run.given());
    assert_eq!(
        prompt.matches("Mend it so that the test passes.").count(),
        1,
        "{prompt}"
    );
    assert!(!prompt.contains("Write one test"), "{prompt}");
    assert!(prompt.contains("`title`, the whole change"), "{prompt}");
    assert!(
        prompt.contains(
            "`title`, `changes`, `summary`, `assumptions` and `why` are of the whole change, the steps \
             before this one included"
        ),
        "{prompt}"
    );
}

#[test]
fn an_agent_that_settles_conflicts_is_not_sent_to_do_its_step_again() {
    let up = taken_up_for(None, Some(base()));
    let steps = [
        to_the_forge(),
        vec![Step::Unanswered, up, conflicts(), told()],
    ];
    let run = following(1, steps.concat());
    let prompt = implementer_prompt(&item(), Assignment::Conflicts, &[], run.given());
    assert!(prompt.contains("- `src/refund.rs`"), "{prompt}");
    assert!(prompt.contains("Keep the old button."), "{prompt}");
    for of_the_step in ["Mend it so that the test passes.", "their words count"] {
        assert!(!prompt.contains(of_the_step), "{prompt}");
    }
}

#[test]
fn a_run_keeps_the_pipeline_it_began_with_and_is_never_read_at_a_step_that_has_none() {
    let run = following(1, to_the_last_checks());
    let kept = serde_json::to_value(&run).unwrap();
    assert_eq!(serde_json::from_value::<Run>(kept.clone()).unwrap(), run);

    let at = |place: usize| {
        let mut kept = kept.clone();
        kept["follows"]["place"] = json!(place);
        serde_json::from_value::<Run>(kept)
    };
    assert_eq!(stands_on(&at(5).unwrap()), Some("review"));
    assert_eq!(stands_on(&at(6).unwrap()), None);
    assert!(at(7).is_err());

    let mut unjudged = kept;
    unjudged["follows"]["pipeline"]["steps"][3]["does"] = json!("review");
    assert!(serde_json::from_value::<Run>(unjudged).is_err());
}

/// The journal of a run as a yw without pipelines writes it, on `base`, with what the checks and the
/// review said and with `more` of what is written only where there is some.
fn journal(base: &str, evidence: &str, asked: u32, more: [&str; 2], state: &str) -> String {
    let [coming, published] = more;
    format!(
        r#"{{"key":"r-1","item":42,"limits":{{"time":[3600,0],"fix_rounds":1,"budget":null,"tokens":null}},"spent":{{"time":[0,0],"known":0,"unpriced":false,"known_tokens":0,"tokens_unknown":false}},"fixes":0,"workplace":{{"tree":"/work/widgets-1","branch":"alice/42-refund","base":"{base}"}},{evidence},"asked":{asked},"exchange":null,"unshown":0,{coming}"agent_in_flight":false,"agent_head":null,"cuts":0,{published}"state":{state}}}"#
    )
}

#[test]
fn a_journal_from_before_pipelines_goes_on_from_the_same_place_and_is_written_as_it_was() {
    let unproven = r#""checks":null,"checked_head":null,"review":null"#;
    let checked_once = r#""checks":[{"name":"tests","passed":true,"output":""}],"checked_head":"cccc3333","review":null"#;
    let proven = r#""checks":[{"name":"tests","passed":true,"output":""}],"checked_head":"cccc3333","review":{"decision":"approve","findings":[]}"#;
    let shown = r#""published":"acme/widgets#7","#;
    let coming = r#""by_word":true,"bringing":{"commit":"dddd4444","base":"dddd4444"},"#;
    let conflicting = r#""by_word":true,"bringing":{"commit":"dddd4444","base":"dddd4444","conflicts":[{"file":"src/refund.rs"}]},"#;
    let asking = r#"{"waiting_for_answer":["Is a refund of zero charged a fee?"]}"#;
    let from = |evidence, asked, more, state| journal("aaaa1111", evidence, asked, more, state);
    let fresh = |state| from(unproven, 0, ["", ""], state);
    let open = |state| from(proven, 0, ["", shown], state);
    let words = State::Implementing(Assignment::Words);
    // The journal, the step the run stands on, and what one more step of a run that goes on leads to.
    for (kept, step, goes_on) in [
        (
            fresh(r#""preparing""#),
            Some("work"),
            Some((prepared(), State::Implementing(Assignment::Item))),
        ),
        (
            from(proven, 0, [coming, shown], r#""preparing""#),
            Some("work"),
            Some((Step::BroughtIn, State::Rechecking)),
        ),
        (
            fresh(r#"{"implementing":"item"}"#),
            Some("work"),
            Some((Step::Implemented, State::Checking)),
        ),
        (
            from(unproven, 1, ["", ""], asking),
            Some("work"),
            Some((answered(), State::Implementing(Assignment::Answers))),
        ),
        (
            from(proven, 1, [conflicting, shown], asking),
            Some("work"),
            Some((answered(), State::Implementing(Assignment::Conflicts))),
        ),
        (
            fresh(r#""checking""#),
            Some("checks"),
            Some((passed(), State::Reviewing)),
        ),
        (
            journal("bbbb2222", unproven, 0, ["", ""], r#""rechecking""#),
            Some("checks"),
            Some((passed(), State::Reviewing)),
        ),
        (
            from(checked_once, 0, ["", ""], r#""reviewing""#),
            Some("review"),
            Some((approved(), State::Publishing)),
        ),
        (
            from(proven, 0, ["", ""], r#""publishing""#),
            None,
            Some((Step::Published(pr()), State::WaitingForPerson(pr()))),
        ),
        (
            open(r#"{"waiting_for_ci":"acme/widgets#7"}"#),
            None,
            Some((told(), words)),
        ),
        (
            open(r#"{"waiting_for_person":"acme/widgets#7"}"#),
            None,
            Some((taken_up(), State::Preparing)),
        ),
        (open(r#"{"merged":"acme/widgets#7"}"#), None, None),
        (open(r#"{"rejected":"acme/widgets#7"}"#), None, None),
        (fresh(r#"{"failed":"agent_failed"}"#), None, None),
        (fresh(r#""stopped""#), None, None),
    ] {
        let run: Run = serde_json::from_str(&kept).unwrap();
        assert_eq!(serde_json::to_string(&run).unwrap(), kept);
        assert_eq!(
            (stands_on(&run), run.place_in_pipeline()),
            (step, None),
            "{kept}"
        );
        assert!(run.pipeline().is_feature());
        if let Some((happens, leads)) = goes_on {
            assert_eq!(*walk(run, [happens]).state(), leads, "{kept}");
        }
    }
}

#[test]
fn a_run_told_to_follow_the_usual_pipeline_is_the_run_it_was() {
    let usual = roomy([]);
    assert_eq!(usual.clone().following(Pipeline::feature().clone()), usual);
}
