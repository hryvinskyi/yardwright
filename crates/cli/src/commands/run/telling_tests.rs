//! Where a run stands, as it is told to a person and to a program.

use serde_json::{Value, json};
use yw_run::{Check, Checks, Decision, Expect, Failure, Finding, Questions, Review, Step};

use super::*;
use crate::commands::run::journal::record::{CiOutcome, RemoteAnswer};
use crate::commands::run::sample::{answered, asked_to_look, followed, place, published, record};

#[test]
fn a_run_with_a_pipeline_of_its_own_is_told_with_the_step_it_stands_on() {
    let asks = Step::Asked(Questions::new(vec!["Which rate?".to_owned()]).unwrap());
    let held = || Step::HeldUp("the disk is full".to_owned());
    let reproduce = json!({"name": "bug", "step": "reproduce", "number": 1, "of": 7});
    let asked = |told: bool| {
        let mut record = followed(vec![asks.clone()]);
        record.told = told;
        record
    };
    let red = json!({"name": "bug", "step": "red", "number": 2, "of": 7});
    let mut has_its_answer = asked(true);
    has_its_answer.remote_answer = Some(RemoteAnswer {
        turn: 1,
        text: "A zero rate.".to_owned(),
    });
    for (record, stands, place) in [
        (
            record(vec![Step::Implemented, held()], true),
            "checking, held up: the disk is full",
            Value::Null,
        ),
        (
            followed(vec![Step::Implemented, held()]),
            "checking (red, step 2 of 7 of bug), held up: the disk is full",
            red,
        ),
        (
            asked(true),
            "waits for your answer to its question (reproduce, step 1 of 7 of bug)",
            reproduce.clone(),
        ),
        (
            asked(false),
            "has something to ask you that is not known to be on its item (reproduce, step 1 of 7 of bug)",
            reproduce.clone(),
        ),
        (
            has_its_answer,
            "has your answer and has yet to go on with it (reproduce, step 1 of 7 of bug)",
            reproduce,
        ),
    ] {
        assert_eq!(describe(&record), stands);
        let told = serde_json::to_value(summary(&record)).unwrap();
        assert_eq!(told.get("pipeline").unwrap_or(&Value::Null), &place);
    }
}

#[test]
fn only_a_run_no_process_is_at_says_to_resume_it_for_what_it_has_left_to_do() {
    let mut unasked = followed(vec![Step::Asked(
        Questions::new(vec!["Which rate?".to_owned()]).unwrap(),
    )]);
    let mut asked = unasked.clone();
    (unasked.told, asked.told) = (false, true);
    let mut has_its_answer = asked.clone();
    has_its_answer.remote_answer = Some(RemoteAnswer {
        turn: 1,
        text: "A zero rate.".to_owned(),
    });
    for (record, advice) in [
        (unasked, Some(" of bug), resume to put it there  ")),
        (answered(false), Some("to you yet, resume to finish  ")),
        (asked, None),
        (has_its_answer, Some(" of bug), resume to go on with it  ")),
        (answered(true), None),
        (
            published(CiOutcome::TimedOut, false),
            Some("no answer in time, resume to wait for its checks again  "),
        ),
        (
            published(CiOutcome::Interrupted, false),
            Some("needs a person, resume once the check has run  "),
        ),
        (
            published(CiOutcome::Accepted, true),
            Some("an earlier commit, resume to renew its text  "),
        ),
        (
            published(CiOutcome::TimedOut, true),
            Some("an earlier commit, resume to wait for its checks again  "),
        ),
        (published(CiOutcome::Accepted, false), None),
        (published(CiOutcome::Refused, false), None),
    ] {
        let left_alone = standing_line(&record, false);
        assert_eq!(left_alone.contains("resume"), advice.is_some());
        assert!(
            left_alone.contains(advice.unwrap_or_default()),
            "{left_alone}"
        );
        for untold in [standing_line(&record, true), describe(&record)] {
            assert!(!untold.contains("resume"), "{untold}");
        }
    }
}

#[test]
fn a_run_that_answered_says_where_its_answer_is_or_that_its_item_is_yet_to_be_handed_over() {
    for (told, stands, reason) in [
        (
            false,
            "answered; its item is not handed over to you yet",
            "handover_pending",
        ),
        (
            true,
            "answered in a note on its item, without a pull request",
            "answered",
        ),
    ] {
        let record = answered(told);
        assert_eq!(describe(&record), stands);
        let summary = serde_json::to_value(summary(&record)).unwrap();
        assert_eq!(summary["state"], "answered");
        assert_eq!(summary["reason"], reason);
    }
}

#[test]
fn a_review_that_its_person_asked_for_is_told_while_it_goes_on_and_by_how_it_ended() {
    let finding = |line| Finding {
        file: "src/refund.rs".parse().unwrap(),
        line,
        problem: "The fee is kept.".to_owned(),
    };
    let judged =
        |decision, found: Vec<Finding>| Step::Reviewed(Review::new(decision, found).unwrap());
    let revise = judged(Decision::Revise, vec![finding(1), finding(2)]);
    let changed = Step::Failed(Failure::ReviewerChangedTheWork);
    let ended = "waits for you on acme/widgets#7; the review you asked for";
    for (steps, stands, told) in [
        (
            vec![],
            "has its tree made ready for the review you asked for".to_owned(),
            Value::Null,
        ),
        (
            vec![Step::Prepared(place())],
            "has a reviewer look at its work, as you asked".to_owned(),
            Value::Null,
        ),
        (
            vec![
                Step::Prepared(place()),
                judged(Decision::Approve, Vec::new()),
            ],
            format!("{ended} approves the work"),
            json!({"ended": "approve", "findings": 0}),
        ),
        (
            vec![Step::Prepared(place()), revise],
            format!("{ended} wants changes: 2 findings"),
            json!({"ended": "revise", "findings": 2}),
        ),
        (
            vec![Step::Prepared(place()), changed],
            format!("{ended} was not done: the reviewer changed the work"),
            json!({"ended": "reviewer_changed_work"}),
        ),
        (
            vec![Step::Stopped],
            format!("{ended} was stopped"),
            json!({"ended": "stopped"}),
        ),
    ] {
        let mut waits = published(CiOutcome::Accepted, false);
        waits.ci = None;
        let record = asked_to_look(waits, steps);
        assert_eq!(describe(&record), stands);
        let summary = serde_json::to_value(summary(&record)).unwrap();
        assert_eq!(
            summary.get("review_on_request").unwrap_or(&Value::Null),
            &told
        );
    }
}

#[test]
fn a_run_that_passes_from_checks_to_other_checks_stands_elsewhere() {
    let passed = || {
        let check = Check {
            name: "tests".to_owned(),
            expect: Expect::Pass,
            passed: true,
            output: String::new(),
            whole: None,
            by: None,
        };
        Step::Checked(Checks::new(vec![check]).unwrap())
    };
    let to_the_required = vec![Step::Implemented, passed(), Step::Implemented];
    let at_checks = followed(to_the_required.clone()).progress.run;
    let at_style = followed([to_the_required, vec![passed()]].concat())
        .progress
        .run;
    assert_eq!(at_checks.state(), at_style.state());
    assert!(stands_elsewhere(&at_checks, &at_style));
    assert!(!stands_elsewhere(&at_style, &at_style));
}
