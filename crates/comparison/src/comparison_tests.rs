//! Which attempt comes next, what the money reaches for, and which records belong to a comparison.

use std::time::Duration;

use super::*;
use crate::attempt::By;
use crate::money::Price;
use crate::plan::Configuration;

fn name(text: &str) -> Name {
    Name::parse(text).unwrap()
}

/// Two configurations of which an attempt may cost 10, and the tasks `a` and `b`, once each.
fn comparison(budget: u64) -> Comparison {
    let configurations = ["now", "quick"].map(|one| Configuration {
        name: name(one),
        limit: Money::from_micros(10),
    });
    let tasks = vec![name("a"), name("b")];
    let fitness = tasks.iter().map(|task| (task.clone(), Fitness::Proven));
    let plan = Plan::new(
        configurations.to_vec(),
        tasks.clone(),
        1,
        Money::from_micros(budget),
    );
    Comparison::of(plan.unwrap(), fitness.collect(), Vec::new()).unwrap()
}

fn ended(end: End, price: Price) -> Ended {
    Ended {
        end,
        took: Duration::from_secs(1),
        price,
    }
}

fn known(price: u64) -> Price {
    Price::Known(Money::from_micros(price))
}

fn slot(task: &str, configuration: &str) -> Slot {
    Slot {
        task: name(task),
        configuration: name(configuration),
        turn: 1,
    }
}

#[test]
fn an_attempt_begins_only_when_the_money_left_reaches_for_all_it_may_cost() {
    for (price, wanted) in [
        (known(4), Next::Make(slot("a", "quick"))),
        (known(5), Next::Make(slot("a", "quick"))),
        (known(6), Next::NoMoney(slot("a", "quick"))),
        // The last answer of a model can take an attempt above its limit.
        (known(12), Next::NoMoney(slot("a", "quick"))),
        (
            Price::AtLeast(Money::from_micros(1)),
            Next::NoMoney(slot("a", "quick")),
        ),
    ] {
        let mut comparison = comparison(15);
        let number = comparison.begin().unwrap().number;
        comparison.end(number, ended(End::Accepted, price)).unwrap();
        assert_eq!(comparison.next(), wanted, "{price:?}");
        let begins = comparison.begin().is_some();
        assert_eq!(begins, matches!(wanted, Next::Make(_)), "{price:?}");
    }
}

#[test]
fn a_price_that_is_not_known_whole_counts_as_the_limit_or_as_the_part_above_it() {
    for (price, left) in [(1, 30), (10, 30), (14, 26)] {
        let mut comparison = comparison(40);
        let number = comparison.begin().unwrap().number;
        let price = Price::AtLeast(Money::from_micros(price));
        comparison.end(number, ended(End::Accepted, price)).unwrap();
        assert_eq!(comparison.money_left(), Money::from_micros(left));
    }
}

#[test]
fn an_attempt_whose_maker_was_cut_off_counts_as_its_limit_and_is_made_again() {
    let mut comparison = comparison(40);
    comparison.begin().unwrap();
    assert_eq!(comparison.money_left(), Money::from_micros(30));
    let again = comparison.begin().unwrap();
    assert_eq!((again.number, &again.slot), (2, &slot("a", "now")));
    assert_eq!(comparison.money_left(), Money::from_micros(20));
}

#[test]
fn only_an_attempt_that_a_person_stopped_is_made_again_after_its_end() {
    let why = || "no matter".to_owned();
    let by = By::Itself;
    for (end, next) in [
        (End::Stopped, "now"),
        (End::Accepted, "quick"),
        (End::NotAccepted { by, why: why() }, "quick"),
        (End::Environment { why: why() }, "quick"),
        (End::Undetermined { why: why() }, "quick"),
    ] {
        let mut comparison = comparison(40);
        let number = comparison.begin().unwrap().number;
        comparison
            .end(number, ended(end.clone(), known(1)))
            .unwrap();
        assert_eq!(comparison.next(), Next::Make(slot("a", next)), "{end:?}");
    }
}

#[test]
fn a_comparison_ends_when_every_attempt_on_the_fit_tasks_was_made() {
    let whole = comparison(40);
    let mut fitness = whole.fitness().clone();
    let why = "its checks accept the state before the work".to_owned();
    fitness.insert(name("a"), Fitness::Unfit { why });
    let mut comparison = Comparison::of(whole.plan().clone(), fitness, Vec::new()).unwrap();
    let mut made = Vec::new();
    while let Some(attempt) = comparison.begin() {
        let number = attempt.number;
        made.push(attempt.slot.clone());
        comparison
            .end(number, ended(End::Accepted, known(1)))
            .unwrap();
    }
    made.sort();
    assert_eq!(made, [slot("b", "now"), slot("b", "quick")]);
    assert_eq!(comparison.next(), Next::Nothing);
}

#[test]
fn an_end_is_written_once_and_to_the_attempt_under_way() {
    let mut comparison = comparison(40);
    let one = || ended(End::Accepted, known(1));
    assert_eq!(comparison.end(1, one()), Err(NotRecorded::NotUnderWay(1)));
    comparison.begin().unwrap();
    assert_eq!(comparison.end(2, one()), Err(NotRecorded::NotUnderWay(2)));
    comparison.end(1, one()).unwrap();
    assert_eq!(comparison.end(1, one()), Err(NotRecorded::NotUnderWay(1)));
}

#[test]
fn records_make_the_same_comparison_again_whatever_their_order() {
    let mut comparison = comparison(40);
    comparison.begin().unwrap();
    comparison.begin().unwrap();
    comparison.end(2, ended(End::Accepted, known(3))).unwrap();
    comparison.begin().unwrap();
    let mut records = comparison.attempts().to_vec();
    records.reverse();
    let again = Comparison::of(
        comparison.plan().clone(),
        comparison.fitness().clone(),
        records,
    );
    assert_eq!(again, Ok(comparison));
}

#[test]
fn a_record_that_the_comparison_has_no_place_for_is_refused() {
    let whole = comparison(40);
    let attempt = |number, task, configuration| Attempt {
        number,
        slot: slot(task, configuration),
        limit: Money::from_micros(10),
        ended: Some(ended(End::Accepted, known(1))),
    };
    let beyond = Attempt {
        slot: Slot {
            turn: 2,
            ..slot("a", "now")
        },
        ..attempt(1, "a", "now")
    };
    let mut unfit = whole.fitness().clone();
    unfit.insert(name("b"), Fitness::Unfit { why: String::new() });
    let mut unseen = whole.fitness().clone();
    unseen.remove(&name("b"));
    let mut strange = whole.fitness().clone();
    strange.insert(name("c"), Fitness::Proven);
    let fine = whole.fitness();
    for (fitness, attempts, wanted) in [
        (fine, vec![attempt(1, "c", "now")], NotRecorded::NotAsked(1)),
        (
            fine,
            vec![attempt(1, "a", "slow")],
            NotRecorded::NotAsked(1),
        ),
        (fine, vec![beyond], NotRecorded::NotAsked(1)),
        (
            &unfit,
            vec![attempt(1, "b", "now")],
            NotRecorded::NotAsked(1),
        ),
        (
            fine,
            vec![attempt(1, "a", "now"), attempt(1, "a", "quick")],
            NotRecorded::NumberTwice(1),
        ),
        (
            fine,
            vec![attempt(1, "a", "now"), attempt(2, "a", "now")],
            NotRecorded::MadeAgain(2),
        ),
        (&unseen, Vec::new(), NotRecorded::TaskNotLookedAt(name("b"))),
        (&strange, Vec::new(), NotRecorded::NoSuchTask(name("c"))),
    ] {
        let refused = Comparison::of(whole.plan().clone(), fitness.clone(), attempts);
        assert_eq!(refused, Err(wanted));
    }
}
