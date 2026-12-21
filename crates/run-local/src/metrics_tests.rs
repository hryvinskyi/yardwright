use std::time::Duration;

use yw_run::{AgentProfile, Failure, Limit, State, Step};

use crate::{Stage, StageMetric, StageResult};

#[test]
fn an_interrupted_stage_reports_unknown_elapsed_time_and_usage() {
    let profile = AgentProfile {
        model: Some("example".to_owned()),
        ..AgentProfile::default()
    };
    let mut stage = StageMetric::started(Stage::Implementing, 2, Some(&profile));
    stage.result = StageResult::Interrupted;
    assert_eq!(
        (stage.duration_ms, stage.tokens, stage.cost_micros),
        (None, None, None)
    );
    assert_eq!(stage.configured_model.as_deref(), Some("example"));
    assert_eq!(stage.reported_model, None);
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
