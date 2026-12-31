use time::Duration;

use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_run::{Check, Checks, Decision, Expect, Limits, Questions, Review, RunKey, Step, Workplace};

use super::*;

/// A run that did `steps` in its tree.
fn after(steps: Vec<Step>) -> Run {
    let limits = Limits::new(Duration::HOUR, 3, None).unwrap();
    let place = Workplace {
        tree: "tree".into(),
        branch: BranchName::parse("work").unwrap(),
        base: CommitSha::parse(&"a".repeat(40)).unwrap(),
        from: None,
    };
    let new = Run::new(RunKey::parse("c-01234567-1").unwrap(), ItemId(1), limits);
    let steps = std::iter::once(Step::Prepared(place)).chain(steps);
    steps.fold(new, |run, step| run.after(step, Spent::default()).unwrap())
}

fn passed() -> Step {
    let check = Check {
        name: "tests".to_owned(),
        expect: Expect::Pass,
        passed: true,
        output: String::new(),
        whole: None,
        by: None,
    };
    Step::Checked(Checks::new(vec![check]).unwrap())
}

#[test]
fn only_what_the_agents_did_counts_against_their_configuration() {
    let by =
        |by: By| move |end: &End| matches!(end, End::NotAccepted { by: said, .. } if *said == by);
    let environment = |end: &End| matches!(end, End::Environment { .. });
    let undetermined = |end: &End| matches!(end, End::Undetermined { .. });
    let itself = by(By::Itself);
    let limit = by(By::Limit);
    let person = by(By::Person);
    type Is<'a> = &'a dyn Fn(&End) -> bool;
    let failed = |failure: Failure| vec![Step::Failed(failure)];
    let broken = || Failure::Broken("no space is left".to_owned());
    let asked = Questions::new(vec!["Which currency?".to_owned()]).unwrap();
    let ends: Vec<(Vec<Step>, Stage, Is<'_>)> = vec![
        (failed(Failure::NothingAdded), Stage::Implementing, &itself),
        (failed(Failure::NoRoundsLeft), Stage::Checking, &itself),
        (
            failed(Failure::ReviewerChangedTheWork),
            Stage::Reviewing,
            &itself,
        ),
        (
            failed(Failure::Limit(Limit::Time)),
            Stage::Implementing,
            &limit,
        ),
        (
            failed(Failure::Limit(Limit::RoleTime)),
            Stage::Implementing,
            &limit,
        ),
        (
            failed(Failure::Limit(Limit::Budget)),
            Stage::Implementing,
            &limit,
        ),
        (
            failed(Failure::Limit(Limit::Tokens)),
            Stage::Implementing,
            &limit,
        ),
        (
            failed(Failure::Limit(Limit::UnknownTokens)),
            Stage::Implementing,
            &undetermined,
        ),
        (
            failed(Failure::AgentFailed),
            Stage::Implementing,
            &undetermined,
        ),
        (
            failed(Failure::WorkChanged("a commit is gone".to_owned())),
            Stage::Checking,
            &undetermined,
        ),
        (failed(broken()), Stage::Implementing, &undetermined),
        (failed(broken()), Stage::Preparing, &environment),
        (vec![Step::Asked(asked)], Stage::Implementing, &person),
        (
            vec![
                Step::Implemented,
                Step::HeldUp("the disk is full".to_owned()),
            ],
            Stage::Checking,
            &environment,
        ),
        (vec![Step::Stopped], Stage::Implementing, &|end| {
            *end == End::Stopped
        }),
        // Its process ended in the middle of the work.
        (Vec::new(), Stage::Implementing, &undetermined),
    ];
    for (steps, last, is_wanted) in ends {
        let told = format!("{steps:?} after {last:?}");
        let known = known_of(&after(steps), Some(last));
        assert!(
            matches!(&known, Known::Ended(end) if is_wanted(end)),
            "{told}: {known:?}"
        );
    }
}

#[test]
fn work_that_would_be_published_is_judged() {
    let approved = Review::new(Decision::Approve, Vec::new()).unwrap();
    let run = after(vec![Step::Implemented, passed(), Step::Reviewed(approved)]);
    assert_eq!(known_of(&run, Some(Stage::Reviewing)), Known::Work);
}

#[test]
fn a_price_that_one_agent_did_not_tell_is_only_known_from_below() {
    let agent = |cost: Option<u64>| {
        let cost = cost.map(yw_run::Money::from_micros);
        Spent::agent(Duration::MINUTE, cost, None)
    };
    let dollar = yw_comparison::Money::from_micros(1_000_000);
    assert_eq!(price_of(agent(Some(1_000_000))), Price::Known(dollar));
    let both = agent(Some(1_000_000)).plus(agent(None));
    assert_eq!(price_of(both), Price::AtLeast(dollar));
}
