//! What is told of a run that follows a pipeline of its own.

use yw_client::private_file::Principal;
use yw_domain::run::step::RunStepBody;
use yw_run::{Check, Checks, Expect, RunKey, Step};

use super::*;
use crate::commands::run::sample::followed;

/// What the one command `name` of a step said of the work.
fn checked(name: &str, passed: bool) -> Step {
    let check = Check {
        name: name.to_owned(),
        expect: if name == "red" {
            Expect::Fail
        } else {
            Expect::Pass
        },
        passed,
        output: String::new(),
        whole: None,
        by: None,
    };
    Step::Checked(Checks::new(vec![check]).unwrap())
}

/// What brings a run to the step after its required checks, which passed.
fn to_the_style() -> Vec<Step> {
    vec![
        Step::Implemented,
        checked("red", true),
        Step::Implemented,
        checked("tests", true),
    ]
}

#[test]
fn each_of_two_steps_of_checks_in_a_row_is_news_though_all_else_is_the_same() {
    let at_style = followed(to_the_style());
    let at_links = followed([to_the_style(), vec![checked("style", true)]].concat());
    let told = news(None, &at_style, None, &[]).unwrap();
    let next = news(Some(&told), &at_links, None, &[]).unwrap();
    assert_eq!(next.report.standing, told.report.standing);
    let steps = [told, next].map(|told| {
        let place = told.report.pipeline.unwrap();
        (place.step().to_string(), place.number(), place.of())
    });
    assert_eq!(
        steps,
        [("style".to_owned(), 5, 7), ("links".to_owned(), 6, 7)]
    );
}

#[test]
fn work_that_a_step_with_its_own_commands_sent_back_is_not_told_as_passing_all_its_checks() {
    let sent_back = followed([to_the_style(), vec![checked("style", false)]].concat());
    let report = report(&sent_back, 1, None, &[]).unwrap();
    assert_eq!(report.standing.checks, ChecksTally::new(0, 1).ok());
}

#[test]
fn what_the_commands_of_a_step_said_is_told_once_beside_the_required_checks() {
    let dir = tempfile::tempdir().unwrap();
    let key = RunKey::parse("r-0123456789ab").unwrap();
    let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
    let _driving = journal.drive().unwrap().unwrap();
    let steps = [
        to_the_style(),
        vec![checked("style", false), Step::Implemented],
    ]
    .concat();
    for done in 0..=steps.len() {
        let record = followed(steps[..done].to_vec());
        journal.write(&record).unwrap();
        journal.write(&record).unwrap();
    }
    let told = journal.steps().after(0, 99, u64::MAX).unwrap();
    let said: Vec<_> = told
        .into_iter()
        .filter_map(|step| match step.body {
            RunStepBody::Checked {
                name,
                passed,
                had_to_fail,
                ..
            } => Some((name.to_string(), passed, had_to_fail)),
            _ => None,
        })
        .collect();
    let each = [
        ("red", true, true),
        ("tests", true, false),
        ("style", false, false),
    ];
    assert_eq!(
        said,
        each.map(|(name, passed, had_to_fail)| (name.to_owned(), passed, had_to_fail))
    );
}
