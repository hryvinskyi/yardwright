use std::time::Duration;

use yw_run::{Failure, Limit, State, Step};

use crate::{Stage, StageMetric, StageResult};

/// An agent's answer that says `text`.
fn explained(text: &str) -> Step {
    Step::Explained {
        text: text.to_owned(),
        said: None,
    }
}

#[test]
fn result_codes_distinguish_current_stage_outcomes_without_child_text() {
    let codes = [
        (
            Step::Failed(Failure::Limit(Limit::Time)),
            StageResult::TimeLimit,
        ),
        (
            Step::Failed(Failure::Limit(Limit::RoleTime)),
            StageResult::RoleTimeout,
        ),
        (
            Step::Failed(Failure::Limit(Limit::Budget)),
            StageResult::BudgetLimit,
        ),
        (
            Step::Failed(Failure::Limit(Limit::Tokens)),
            StageResult::TokenLimit,
        ),
        (
            Step::Failed(Failure::Limit(Limit::UnknownTokens)),
            StageResult::UsageUnknown,
        ),
        (
            Step::Failed(Failure::NoRoundsLeft),
            StageResult::RoundsExhausted,
        ),
        (
            Step::Failed(Failure::ReviewerChangedTheWork),
            StageResult::ReviewerChangedWork,
        ),
        (
            Step::Failed(Failure::WorkChanged("PRIVATE".to_owned())),
            StageResult::WorkChanged,
        ),
        (
            Step::Failed(Failure::Broken("PRIVATE".to_owned())),
            StageResult::Failed,
        ),
        (Step::Stopped, StageResult::Stopped),
        (explained("PRIVATE"), StageResult::Passed),
        (explained(" \n"), StageResult::AgentFailed),
    ];
    for (step, reason) in codes {
        let stage = StageMetric::started(Stage::Checking, 2, None)
            .finished(Duration::from_micros(1_250), StageResult::step(&step));
        assert_eq!(stage.result, reason);
        assert_eq!(stage.duration_ms, Some(1));
        assert!(!serde_json::to_string(&stage).unwrap().contains("PRIVATE"));
    }
    assert_eq!(Stage::of(&State::Checking), Some(Stage::Checking));
    assert_eq!(Stage::of(&State::Stopped), None);
}
