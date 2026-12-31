//! What a plan may hold, and in which order its attempts come.

use std::collections::BTreeMap;

use super::*;

const LIMIT: Money = Money::from_micros(10);
const BUDGET: Money = Money::from_micros(100);

fn name(text: &str) -> Name {
    Name::parse(text).unwrap()
}

fn numbered(letter: char, count: usize) -> Vec<Name> {
    (0..count)
        .map(|one| name(&format!("{letter}{one}")))
        .collect()
}

fn configurations(names: Vec<Name>) -> Vec<Configuration> {
    let limit = LIMIT;
    names
        .into_iter()
        .map(|name| Configuration { name, limit })
        .collect()
}

fn plan(of: usize, tasks: usize, turns: u32) -> Result<Plan, PlanError> {
    Plan::new(
        configurations(numbered('c', of)),
        numbered('t', tasks),
        turns,
        BUDGET,
    )
}

#[test]
fn a_plan_has_something_to_compare_and_no_more_than_can_be_looked_over() {
    for ((of, tasks, turns), wanted) in [
        ((1, 1, 1), Err(PlanError::Configurations(1))),
        ((2, 1, 1), Ok(())),
        ((6, 50, 10), Ok(())),
        ((7, 1, 1), Err(PlanError::Configurations(7))),
        ((2, 0, 1), Err(PlanError::Tasks(0))),
        ((2, 51, 1), Err(PlanError::Tasks(51))),
        ((2, 1, 0), Err(PlanError::Turns(0))),
        ((2, 1, 11), Err(PlanError::Turns(11))),
    ] {
        assert_eq!(
            plan(of, tasks, turns).map(|_| ()),
            wanted,
            "{of} {tasks} {turns}"
        );
    }
}

#[test]
fn a_name_stands_for_one_configuration_and_for_one_task() {
    let same = || vec![name("same"), name("other"), name("same")];
    let twice = Plan::new(configurations(same()), numbered('t', 1), 1, BUDGET);
    assert_eq!(twice, Err(PlanError::ConfigurationTwice(name("same"))));
    let twice = Plan::new(configurations(numbered('c', 2)), same(), 1, BUDGET);
    assert_eq!(twice, Err(PlanError::TaskTwice(name("same"))));
}

#[test]
fn a_plan_that_could_not_begin_one_of_its_attempts_is_refused() {
    let mut two = configurations(numbered('c', 2));
    two[1].limit = BUDGET;
    assert!(Plan::new(two.clone(), numbered('t', 1), 1, BUDGET).is_ok());
    two[1].limit = BUDGET.and(Money::from_micros(1));
    let refused = Plan::new(two, numbered('t', 1), 1, BUDGET);
    assert_eq!(refused, Err(PlanError::NoMoneyFor(name("c1"))));
}

#[test]
fn a_name_can_be_typed_and_is_no_path() {
    let longest = "a".repeat(Name::MAX_CHARS);
    for text in ["now", "2-quick_one.b", longest.as_str()] {
        assert!(Name::parse(text).is_ok(), "{text}");
    }
    let too_long = "a".repeat(Name::MAX_CHARS + 1);
    for text in [
        "",
        "..",
        "-now",
        "a/b",
        "a b",
        "a\n",
        "ціна",
        too_long.as_str(),
    ] {
        assert_eq!(Name::parse(text), Err(NotAName), "{text}");
    }
}

#[test]
fn wherever_the_attempts_break_off_no_configuration_had_more_than_one_above_another() {
    let plan = plan(3, 4, 2).unwrap();
    let mut made: BTreeMap<Name, u32> = BTreeMap::new();
    for one in plan.configurations() {
        made.insert(one.name.clone(), 0);
    }
    let mut count = 0;
    for slot in plan.slots() {
        *made.get_mut(&slot.configuration).unwrap() += 1;
        let most = made.values().max().unwrap();
        let least = made.values().min().unwrap();
        assert!(most - least <= 1, "{slot:?}");
        count += 1;
    }
    assert_eq!(count, 3 * 4 * 2);
}

#[test]
fn each_configuration_is_the_first_at_a_task_as_often_as_the_others() {
    let plan = plan(2, 2, 2).unwrap();
    let slots: Vec<_> = plan.slots().collect();
    let order: Vec<_> = slots
        .iter()
        .map(|slot| (slot.turn, slot.task.as_str(), slot.configuration.as_str()))
        .collect();
    assert_eq!(
        order,
        [
            (1, "t0", "c0"),
            (1, "t0", "c1"),
            (1, "t1", "c1"),
            (1, "t1", "c0"),
            (2, "t0", "c0"),
            (2, "t0", "c1"),
            (2, "t1", "c1"),
            (2, "t1", "c0"),
        ]
    );
}
