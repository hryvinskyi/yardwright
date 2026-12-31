//! What makes a candidate another one, and which commands make a scenario.

use std::collections::BTreeSet;

use super::*;
use crate::change::{Need, Needed};

fn step(name: &str, command: &str) -> Step {
    Step {
        name: name.to_owned(),
        command: command.to_owned(),
        timeout_ms: None,
    }
}

fn change(name: &str, digit: &str) -> Change {
    Change {
        name: ChangeName::parse(name).unwrap(),
        revision: Revision::parse(digit.repeat(40)).unwrap(),
        needs: Vec::new(),
        is_in_base: false,
    }
}

/// All that a candidate is made of, for a case to change one thing in.
struct Made {
    base: &'static str,
    order: Vec<Change>,
    prepare: Vec<Step>,
    checks: Vec<Step>,
    clean: bool,
    variables: &'static [&'static str],
    recipient: &'static str,
}

impl Made {
    fn new() -> Self {
        Self {
            base: "0",
            order: vec![change("#12", "1"), change("#13", "2")],
            prepare: vec![step("install", "./install")],
            checks: vec![step("unit", "./check unit"), step("lint", "./check lint")],
            clean: false,
            variables: &["EXAMPLE_HOME", "EXAMPLE_CACHE"],
            recipient: "staging",
        }
    }

    fn id(self) -> String {
        let variables = self.variables.iter().map(|one| (*one).to_owned()).collect();
        let scenario = Scenario::new(self.prepare, self.checks, self.clean, variables).unwrap();
        let base = Revision::parse(self.base.repeat(40)).unwrap();
        let candidate = Candidate::new(base, &self.order, scenario, self.recipient.to_owned());
        candidate.id().unwrap().to_string()
    }
}

#[test]
fn a_candidate_is_another_one_as_soon_as_anything_that_decides_the_result_is() {
    let limited = Step {
        timeout_ms: Some(60_000),
        ..step("unit", "./check unit")
    };
    let others = [
        Made {
            base: "f",
            ..Made::new()
        },
        Made {
            order: vec![change("#12", "3"), change("#13", "2")],
            ..Made::new()
        },
        Made {
            order: vec![change("#13", "2"), change("#12", "1")],
            ..Made::new()
        },
        Made {
            order: vec![change("#12", "1")],
            ..Made::new()
        },
        Made {
            order: vec![change("#12", "1"), change("#14", "2")],
            ..Made::new()
        },
        Made {
            prepare: vec![],
            ..Made::new()
        },
        Made {
            prepare: vec![step("install", "./install --all")],
            ..Made::new()
        },
        Made {
            checks: vec![step("lint", "./check lint"), step("unit", "./check unit")],
            ..Made::new()
        },
        Made {
            checks: vec![limited, step("lint", "./check lint")],
            ..Made::new()
        },
        Made {
            clean: true,
            ..Made::new()
        },
        Made {
            variables: &["EXAMPLE_HOME"],
            ..Made::new()
        },
        Made {
            recipient: "production",
            ..Made::new()
        },
    ];
    let count = others.len() + 1;
    let ids = others.into_iter().chain([Made::new()]).map(Made::id);
    assert_eq!(ids.collect::<BTreeSet<_>>().len(), count);
}

#[test]
fn what_decides_nothing_about_the_result_leaves_a_candidate_what_it_was() {
    let mut order = vec![change("#12", "1"), change("#13", "2")];
    order[1].needs.push(Need {
        of: Needed::Outside("#7".to_owned()),
        known_from: "the tracker".to_owned(),
    });
    let same = Made {
        order,
        variables: &["EXAMPLE_CACHE", "EXAMPLE_HOME", "EXAMPLE_HOME"],
        ..Made::new()
    };
    assert_eq!(same.id(), Made::new().id());
}

#[test]
fn a_candidate_that_was_written_down_is_found_again_by_later_versions() {
    assert_eq!(
        Made::new().id(),
        "2c507b95877f7cf8c2adb03795d52e15b0654933dcc9d840a6faae40e78c32e0"
    );
}

#[test]
fn a_scenario_checks_something_and_calls_no_two_commands_the_same() {
    let made = |prepare, checks| Scenario::new(prepare, checks, false, BTreeSet::new());
    let unit = || step("unit", "./check unit");
    assert_eq!(made(vec![unit()], vec![]), Err(ScenarioError::NoChecks));
    let twice = Err(ScenarioError::Twice("unit".to_owned()));
    assert_eq!(made(vec![unit()], vec![unit()]), twice);
    assert_eq!(made(vec![], vec![unit(), unit()]), twice);
}
