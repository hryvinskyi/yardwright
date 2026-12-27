//! Where a run stands, as it is told to a person and to a program.

use serde_json::{Value, json};
use yw_run::{Check, Checks, Expect, Questions, Step};

use super::*;
use crate::commands::run::sample::{answered, followed, record};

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
            "has something to ask you that is not known to be on its item, resume to put it there (reproduce, step 1 of 7 of bug)",
            reproduce,
        ),
    ] {
        assert_eq!(describe(&record), stands);
        let told = serde_json::to_value(summary(&record)).unwrap();
        assert_eq!(told.get("pipeline").unwrap_or(&Value::Null), &place);
    }
}

#[test]
fn a_run_that_answered_says_where_its_answer_is_or_that_its_item_is_yet_to_be_handed_over() {
    for (told, stands, reason) in [
        (
            false,
            "answered; its item is not handed over to you yet, resume to finish",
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
fn a_run_that_passes_from_checks_to_other_checks_stands_elsewhere() {
    let passed = || {
        let check = Check {
            name: "tests".to_owned(),
            expect: Expect::Pass,
            passed: true,
            output: String::new(),
            whole: None,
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
