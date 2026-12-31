//! What is counted, what is called a regression, and what is said where a number is missing.

use std::collections::BTreeMap;

use super::*;
use crate::plan::{Configuration, Plan};

fn name(text: &str) -> Name {
    Name::parse(text).unwrap()
}

fn refused(by: By) -> End {
    End::NotAccepted {
        by,
        why: "refused".to_owned(),
    }
}

fn environment() -> End {
    End::Environment {
        why: "the disk is full".to_owned(),
    }
}

fn undetermined() -> End {
    End::Undetermined {
        why: "no answer".to_owned(),
    }
}

/// `now` and `quick` at the task `rounding`, turn by turn: the attempts of both ended as given, a
/// second and 10 each. Nothing stands for an attempt that nobody made.
fn turns(ends: &[(Option<End>, Option<End>)]) -> Comparison {
    let mut attempts = Vec::new();
    for (turn, (now, quick)) in (1..).zip(ends) {
        for (configuration, end) in [("now", now), ("quick", quick)] {
            if let Some(end) = end {
                attempts.push(attempt(configuration, turn, Some(end.clone())));
            }
        }
    }
    of(u32::try_from(ends.len()).unwrap(), attempts)
}

fn attempt(configuration: &str, turn: u32, end: Option<End>) -> Attempt {
    Attempt {
        number: 0,
        slot: Slot {
            task: name("rounding"),
            configuration: name(configuration),
            turn,
        },
        limit: Money::from_micros(20),
        ended: end.map(|end| Ended {
            end,
            took: Duration::from_secs(1),
            price: Price::Known(Money::from_micros(10)),
        }),
    }
}

/// The attempts numbered in the order in which they stand.
fn of(turns: u32, attempts: Vec<Attempt>) -> Comparison {
    let configurations = ["now", "quick"].map(|one| Configuration {
        name: name(one),
        limit: Money::from_micros(20),
    });
    let plan = Plan::new(
        configurations.to_vec(),
        vec![name("rounding")],
        turns,
        Money::from_micros(1_000),
    );
    let fitness = BTreeMap::from([(name("rounding"), Fitness::Proven)]);
    let attempts = (1..)
        .zip(attempts)
        .map(|(number, attempt)| Attempt { number, ..attempt });
    Comparison::of(plan.unwrap(), fitness, attempts.collect()).unwrap()
}

/// So many accepted attempts, then so many refused ones, then so many without a verdict.
fn tally(accepted: usize, refused_ones: usize, open: usize) -> Vec<Option<End>> {
    let mut ends = vec![Some(End::Accepted); accepted];
    ends.extend(vec![Some(refused(By::Checks)); refused_ones]);
    ends.extend(vec![Some(environment()); open]);
    ends
}

#[test]
fn a_regression_is_one_whatever_the_open_attempts_would_have_shown() {
    for (now, quick, wanted) in [
        (tally(3, 0, 0), tally(2, 1, 0), Change::Regression),
        (tally(3, 0, 0), tally(1, 1, 1), Change::Regression),
        (tally(3, 0, 0), tally(2, 0, 1), Change::PossibleRegression),
        (tally(2, 1, 0), tally(2, 1, 0), Change::Same),
        (tally(0, 3, 0), tally(0, 3, 0), Change::Same),
        (tally(2, 0, 1), tally(3, 0, 0), Change::PossibleImprovement),
        (tally(1, 1, 1), tally(3, 0, 0), Change::Improvement),
    ] {
        let ends: Vec<_> = now.into_iter().zip(quick).collect();
        let report = turns(&ends).report(false);
        assert_eq!(report.against_first[0].tasks[0].change, wanted, "{ends:?}");
    }
}

#[test]
fn an_attempt_that_nobody_made_is_as_open_as_one_without_a_verdict() {
    let ends = [
        (Some(End::Accepted), Some(End::Accepted)),
        (Some(End::Accepted), None),
    ];
    let against = &turns(&ends).report(false).against_first[0];
    assert_eq!(against.tasks[0].change, Change::PossibleRegression);
    assert_eq!((against.both, against.without_verdict), (1, 1));
}

#[test]
fn two_configurations_are_held_against_each_other_pair_by_pair() {
    let accepted = || Some(End::Accepted);
    let refused = || Some(refused(By::Checks));
    let report = turns(&[
        (accepted(), accepted()),
        (accepted(), refused()),
        (accepted(), refused()),
        (refused(), accepted()),
        (refused(), refused()),
        (accepted(), Some(undetermined())),
        (Some(environment()), accepted()),
    ])
    .report(false);
    let against = &report.against_first[0];
    let pairs = [
        against.both,
        against.only_first,
        against.only_this,
        against.neither,
        against.without_verdict,
    ];
    assert_eq!(pairs, [1, 2, 1, 1, 2]);
    assert_eq!(
        report.against_first.len(),
        1,
        "the first is held against nothing"
    );
}

#[test]
fn what_has_no_verdict_is_neither_accepted_nor_refused_and_is_listed_with_its_reason() {
    let report = turns(&[
        (Some(End::Accepted), Some(environment())),
        (Some(End::Accepted), Some(undetermined())),
        (Some(End::Accepted), Some(refused(By::Limit))),
        (Some(End::Accepted), Some(refused(By::Person))),
    ])
    .report(false);
    let quick = &report.configurations[1];
    assert_eq!(
        (quick.asked, quick.made, quick.judged, quick.accepted),
        (4, 4, 2, 0)
    );
    assert_eq!((quick.environment, quick.undetermined), (1, 1));
    assert_eq!((quick.ended_by_limit, quick.needed_a_person), (1, 1));
    let reasons: Vec<_> = report.left_open.into_iter().map(|one| one.why).collect();
    assert_eq!(
        reasons,
        [
            WhyOpen::Environment("the disk is full".to_owned()),
            WhyOpen::Undetermined("no answer".to_owned()),
        ]
    );
    assert!(report.uneven);
}

#[test]
fn configurations_with_as_many_open_attempts_are_even() {
    let report = turns(&[
        (Some(End::Accepted), Some(environment())),
        (Some(undetermined()), Some(End::Accepted)),
    ])
    .report(false);
    assert!(!report.uneven);
}

#[test]
fn an_attempt_that_was_not_made_says_what_it_waits_for() {
    let begun = attempt("now", 1, None);
    let stopped = attempt("quick", 1, Some(End::Stopped));
    let report = of(2, vec![begun.clone(), stopped.clone()]).report(false);
    let reasons: Vec<_> = report.left_open.into_iter().map(|one| one.why).collect();
    assert_eq!(
        reasons,
        [
            WhyOpen::NoEnd,
            WhyOpen::Stopped,
            WhyOpen::Waiting,
            WhyOpen::Waiting
        ]
    );

    let mut dear = attempt("quick", 1, Some(End::Stopped));
    if let Some(ended) = &mut dear.ended {
        ended.price = Price::Known(Money::from_micros(990));
    }
    let report = of(2, vec![begun.clone(), dear.clone()]).report(false);
    let reasons: Vec<_> = report.left_open.into_iter().map(|one| one.why).collect();
    let no_money = || WhyOpen::NoMoney;
    assert_eq!(
        reasons,
        [WhyOpen::NoEnd, no_money(), no_money(), no_money()]
    );

    // What the last one holds back can be left once it has ended, unless it was cut off.
    let comparison = of(2, vec![dear, begun]);
    let waits = || WhyOpen::Waiting;
    for (under_way, rest) in [
        (true, [WhyOpen::Stopped, waits(), waits()]),
        (false, [no_money(), no_money(), no_money()]),
    ] {
        let report = comparison.report(under_way);
        let mut reasons = report.left_open.into_iter().map(|one| one.why);
        assert_eq!(reasons.next(), Some(WhyOpen::NoEnd));
        assert_eq!(reasons.collect::<Vec<_>>(), rest);
    }
}

#[test]
fn an_accepted_result_costs_all_that_was_spent_for_it_or_the_reason_is_said() {
    let priced = |end, price| {
        let mut one = attempt("now", 1, Some(end));
        if let Some(ended) = &mut one.ended {
            ended.price = price;
        }
        one
    };
    let known = |micros| Price::Known(Money::from_micros(micros));
    let at_least = |micros| Price::AtLeast(Money::from_micros(micros));
    let checks = || refused(By::Checks);
    let accepted = || End::Accepted;
    let exactly = |micros| PerAccepted::Exactly(Money::from_micros(micros));
    for (made, wanted) in [
        (
            vec![priced(accepted(), known(5)), priced(checks(), known(6))],
            exactly(11),
        ),
        (
            vec![
                priced(accepted(), known(5)),
                priced(environment(), known(6)),
            ],
            exactly(11),
        ),
        (
            vec![priced(accepted(), known(5)), priced(accepted(), known(6))],
            exactly(6),
        ),
        (vec![priced(accepted(), known(0))], exactly(0)),
        (
            vec![priced(accepted(), known(5)), priced(checks(), at_least(1))],
            PerAccepted::AtLeast(Money::from_micros(6)),
        ),
        (
            vec![priced(accepted(), known(5)), attempt("now", 1, None)],
            PerAccepted::AtLeast(Money::from_micros(5)),
        ),
        (
            vec![
                priced(accepted(), at_least(0)),
                priced(checks(), at_least(0)),
            ],
            PerAccepted::Unknown(NoPrice::NothingPriced),
        ),
        (
            vec![priced(checks(), known(5))],
            PerAccepted::Unknown(NoPrice::NothingAccepted),
        ),
    ] {
        let turned = (1..).zip(made).map(|(turn, mut one)| {
            one.slot.turn = turn;
            one
        });
        let report = of(3, turned.collect()).report(false);
        assert_eq!(report.configurations[0].per_accepted, wanted);
    }
}

#[test]
fn the_time_is_that_of_the_attempts_with_a_verdict() {
    let took = |turn, end, seconds| {
        let mut one = attempt("now", turn, Some(end));
        if let Some(ended) = &mut one.ended {
            ended.took = Duration::from_secs(seconds);
        }
        one
    };
    let mut attempts = vec![
        took(1, End::Accepted, 9),
        took(2, refused(By::Limit), 60),
        took(3, environment(), 1),
        took(4, End::Accepted, 5),
    ];
    let times =
        |attempts: &[Attempt]| of(5, attempts.to_vec()).report(false).configurations[0].times;
    let wanted = |shortest, median, longest| {
        Some(Times {
            shortest,
            median,
            longest,
        })
    };
    assert_eq!(times(&attempts), wanted(5_000, 9_000, 60_000));
    attempts.push(took(5, End::Accepted, 11));
    assert_eq!(times(&attempts), wanted(5_000, 10_000, 60_000));
    assert_eq!(times(&attempts[2..3]), None);
}
