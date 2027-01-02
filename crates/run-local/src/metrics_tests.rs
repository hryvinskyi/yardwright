use std::time::Duration;

use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::item::SendingKey;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::wishes::WordsWish;
use yw_domain::run::words::{RunWords, SaidToRun, WordPictures};
use yw_run::{
    Check, Checks, Decision, Expect, Failure, Limit, Limits, LookOver, Review, ReviewRequest, Run,
    RunKey, Spent, State, Step, Workplace,
};

use crate::{Stage, StageMetric, StageResult};

/// An agent's answer that says `text`.
fn explained(text: &str) -> Step {
    Step::Explained {
        text: text.to_owned(),
        outcome: None,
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

/// A run whose agent failed on its open pull request, and whose person asked for a review since.
fn looked_over_after_a_failure() -> Run {
    let place = Workplace {
        tree: "tree".into(),
        branch: BranchName::parse("alice/1-work").unwrap(),
        base: CommitSha::parse(&"a".repeat(40)).unwrap(),
        from: None,
    };
    let check = Check {
        name: "tests".to_owned(),
        expect: Expect::Pass,
        passed: true,
        output: String::new(),
        whole: None,
        by: None,
    };
    let words = |wish| SaidToRun {
        key: SendingKey::parse("w-1").unwrap(),
        text: RunWords::parse("Look at the rounding.").unwrap(),
        pictures: WordPictures::default(),
        wish,
    };
    let request = ReviewRequest::try_from(words(Some(WordsWish::for_review(None)))).unwrap();
    let limits = Limits::new(time::Duration::HOUR, 0, None).unwrap();
    [
        Step::Prepared(place.clone()),
        Step::Implemented,
        Step::Checked(Checks::new(vec![check]).unwrap()),
        Step::Reviewed(Review::new(Decision::Approve, Vec::new()).unwrap()),
        Step::Published(PrRef::parse("acme/widgets#7").unwrap()),
        Step::AwaitsCi,
        Step::Failed(Failure::AgentFailed),
        Step::LookOver(Box::new(LookOver {
            place: place.clone(),
            request,
        })),
        Step::Prepared(place),
    ]
    .into_iter()
    .fold(
        Run::new(RunKey::parse("r-1").unwrap(), ItemId(1), limits),
        |run, step| run.after(step, Spent::default()).unwrap(),
    )
}

#[test]
fn a_review_on_request_ends_by_its_own_result_and_not_by_how_the_work_before_it_ended() {
    let was = looked_over_after_a_failure();
    let approved = Step::Reviewed(Review::new(Decision::Approve, Vec::new()).unwrap());
    for (step, result) in [
        (approved, StageResult::Passed),
        (Step::CutOff, StageResult::AgentFailed),
        (
            Step::Failed(Failure::ReviewerChangedTheWork),
            StageResult::ReviewerChangedWork,
        ),
        (Step::Stopped, StageResult::Stopped),
    ] {
        let of_step = StageResult::step(&step);
        let run = was.after(step, Spent::default()).unwrap();
        assert_eq!(StageResult::of_stage(&was, &run, of_step), result);
    }
    let over_the_limit = Spent::time(time::Duration::HOUR);
    let run = was.after(Step::CutOff, over_the_limit).unwrap();
    let result = StageResult::of_stage(&was, &run, StageResult::AgentFailed);
    assert_eq!(result, StageResult::TimeLimit);
}
