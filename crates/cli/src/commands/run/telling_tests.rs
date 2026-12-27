//! Where a run stands, as it is told to a person and to a program.

use serde_json::{Value, json};
use yw_run::{Check, Checks, Expect, Questions, Step};

use super::*;
use crate::commands::run::sample::{followed, record};

#[test]
fn a_run_with_a_pipeline_of_its_own_is_told_with_the_step_it_stands_on() {
    let asks = Step::Asked(Questions::new(vec!["Which rate?".to_owned()]).unwrap());
    let held = || Step::HeldUp("the disk is full".to_owned());
    let reproduce = json!({"name": "bug", "step": "reproduce", "number": 1, "of": 7});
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
            followed(vec![asks]),
            "waits for your answer to its question (reproduce, step 1 of 7 of bug)",
            reproduce,
        ),
    ] {
        assert_eq!(describe(&record), stands);
        let told = serde_json::to_value(summary(&record)).unwrap();
        assert_eq!(told.get("pipeline").unwrap_or(&Value::Null), &place);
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
