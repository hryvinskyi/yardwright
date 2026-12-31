//! What the attempts of a comparison show.

use std::time::Duration;

use serde::Serialize;

use crate::attempt::{Attempt, By, End, Ended, Slot};
use crate::comparison::{Comparison, Fitness, Next};
use crate::money::{Money, Price};
use crate::plan::Name;

/// What the attempts of a comparison show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    /// Each configuration by itself, in the order of the plan.
    pub configurations: Vec<Standing>,
    /// Each other configuration beside the first.
    pub against_first: Vec<Against>,
    /// The tasks that no configuration did.
    pub unfit: Vec<Unfit>,
    /// The tasks of which nobody showed that they can be solved.
    pub unproven: Vec<Name>,
    /// Every attempt that the plan asks for and that has no verdict.
    pub left_open: Vec<LeftOpen>,
    /// Whether one configuration has more attempts without a verdict than another. What is counted
    /// of them is not the same then.
    pub uneven: bool,
}

/// A configuration by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Standing {
    /// What it is called.
    pub name: Name,
    /// How many attempts the plan asks of it.
    pub asked: usize,
    /// How many of them ended for good.
    pub made: usize,
    /// How many of those have a verdict.
    pub judged: usize,
    /// How many of those were accepted.
    pub accepted: usize,
    /// How many failed for what they run in.
    pub environment: usize,
    /// How many ended so that nobody can tell whose failure it was.
    pub undetermined: usize,
    /// How many were ended by a limit.
    pub ended_by_limit: usize,
    /// How many could not go on without a person.
    pub needed_a_person: usize,
    /// How long the attempts with a verdict worked; nothing without one.
    pub times: Option<Times>,
    /// What all its attempts cost, those that were cut off or stopped too.
    pub cost: Cost,
    /// The same for each accepted one.
    pub per_accepted: PerAccepted,
}

/// How long attempts worked, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Times {
    /// The shortest.
    pub shortest: u64,
    /// The one in the middle, or halfway between the two in the middle.
    pub median: u64,
    /// The longest.
    pub longest: u64,
}

/// What attempts cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Cost {
    /// The part that is known.
    pub known: Money,
    /// Of how many attempts the price is not known, or not whole.
    pub unpriced: usize,
}

/// What an accepted result cost, with all that was spent on those that were not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PerAccepted {
    /// This much.
    Exactly(Money),
    /// This much or more: some attempts have no price.
    AtLeast(Money),
    /// Nothing can be said.
    Unknown(NoPrice),
}

/// Why an accepted result has no price.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoPrice {
    /// There is no accepted result.
    NothingAccepted,
    /// No attempt has a price.
    NothingPriced,
}

/// A configuration beside the first one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Against {
    /// What it is called.
    pub name: Name,
    /// In how many pairs both were accepted.
    pub both: usize,
    /// In how many only the first configuration was.
    pub only_first: usize,
    /// In how many only this one was.
    pub only_this: usize,
    /// In how many neither was.
    pub neither: usize,
    /// In how many one of the two has no verdict, or both.
    pub without_verdict: usize,
    /// The same by tasks.
    pub tasks: Vec<TaskChange>,
}

/// What became of a task under another configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskChange {
    /// The task.
    pub task: Name,
    /// How many attempts of the first configuration were accepted.
    pub first: usize,
    /// How many of this one.
    pub this: usize,
    /// How many attempts of the first configuration have no verdict.
    pub first_open: usize,
    /// How many of this one.
    pub this_open: usize,
    /// What follows from that.
    pub change: Change,
}

/// What follows from how often two configurations were accepted on one task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// The first was accepted more often, and still is when all that is open of the other were
    /// accepted.
    Regression,
    /// The first was accepted more often, and what is open of the other can explain it.
    PossibleRegression,
    /// Both were accepted alike.
    Same,
    /// The other was accepted more often, and what is open of the first can explain it.
    PossibleImprovement,
    /// The other was accepted more often, and still is when all that is open of the first were
    /// accepted.
    Improvement,
}

/// A task that no configuration did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Unfit {
    /// The task.
    pub task: Name,
    /// What is wrong with it.
    pub why: String,
}

/// An attempt without a verdict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LeftOpen {
    /// Which one.
    #[serde(flatten)]
    pub slot: Slot,
    /// Why it has none.
    pub why: WhyOpen,
}

/// Why an attempt has no verdict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyOpen {
    /// What it runs in failed.
    Environment(String),
    /// Whose failure it was cannot be told.
    Undetermined(String),
    /// The money does not reach for it, or for one that comes before it.
    NoMoney,
    /// It began, and its end is not on record.
    NoEnd,
    /// The one that was made does not count, and it is made again.
    Stopped,
    /// Its turn has not come.
    Waiting,
}

impl Comparison {
    /// What the attempts so far show. The same attempts give the same report. The last one can be
    /// `under_way`, or else one without an end was cut off.
    pub fn report(&self, under_way: bool) -> Report {
        let configurations: Vec<_> = self
            .plan()
            .configurations()
            .iter()
            .map(|one| self.standing(&one.name))
            .collect();
        let mut without_verdict = configurations.iter().map(|one| one.asked - one.judged);
        let of_the_first = without_verdict.next();
        let uneven = without_verdict.any(|count| Some(count) != of_the_first);
        let mut unfit = Vec::new();
        let mut unproven = Vec::new();
        for task in self.plan().tasks() {
            match self.fitness().get(task) {
                Some(Fitness::Unfit { why }) => unfit.push(Unfit {
                    task: task.clone(),
                    why: why.clone(),
                }),
                Some(Fitness::Unproven) => unproven.push(task.clone()),
                Some(Fitness::Proven) | None => {}
            }
        }
        Report {
            against_first: self.against_first(),
            configurations,
            unfit,
            unproven,
            left_open: self.left_open(under_way),
            uneven,
        }
    }

    fn standing(&self, name: &Name) -> Standing {
        let asked: Vec<_> = self
            .asked()
            .filter(|slot| slot.configuration == *name)
            .collect();
        let ends: Vec<&Ended> = asked.iter().filter_map(|slot| self.end_of(slot)).collect();
        let count = |of: fn(&End) -> bool| ends.iter().filter(|ended| of(&ended.end)).count();
        let accepted = count(|end| verdict(end) == Some(true));
        let cost = cost(
            self.attempts()
                .iter()
                .filter(|attempt| attempt.slot.configuration == *name),
        );
        let judged = ends.iter().filter(|ended| verdict(&ended.end).is_some());
        Standing {
            name: name.clone(),
            asked: asked.len(),
            made: ends.len(),
            judged: judged.clone().count(),
            accepted,
            environment: count(|end| matches!(end, End::Environment { .. })),
            undetermined: count(|end| matches!(end, End::Undetermined { .. })),
            ended_by_limit: count(|end| matches!(end, End::NotAccepted { by: By::Limit, .. })),
            needed_a_person: count(|end| matches!(end, End::NotAccepted { by: By::Person, .. })),
            times: times(judged.map(|ended| ended.took)),
            cost,
            per_accepted: per_accepted(cost, accepted),
        }
    }

    fn against_first(&self) -> Vec<Against> {
        let Some((first, others)) = self.plan().configurations().split_first() else {
            return Vec::new();
        };
        others
            .iter()
            .map(|other| self.against(&first.name, &other.name))
            .collect()
    }

    fn against(&self, first: &Name, name: &Name) -> Against {
        let mut against = Against {
            name: name.clone(),
            both: 0,
            only_first: 0,
            only_this: 0,
            neither: 0,
            without_verdict: 0,
            tasks: Vec::new(),
        };
        let done = self
            .plan()
            .tasks()
            .iter()
            .filter(|task| !self.leaves_out(task));
        for task in done {
            let mut of_first = Tally::default();
            let mut of_this = Tally::default();
            for turn in 1..=self.plan().turns() {
                let one = self.verdict_of(task, first, turn);
                let other = self.verdict_of(task, name, turn);
                of_first.add(one);
                of_this.add(other);
                match (one, other) {
                    (Some(true), Some(true)) => against.both += 1,
                    (Some(true), Some(false)) => against.only_first += 1,
                    (Some(false), Some(true)) => against.only_this += 1,
                    (Some(false), Some(false)) => against.neither += 1,
                    (None, _) | (_, None) => against.without_verdict += 1,
                }
            }
            against.tasks.push(TaskChange {
                task: task.clone(),
                first: of_first.accepted,
                this: of_this.accepted,
                first_open: of_first.open,
                this_open: of_this.open,
                change: change(of_first, of_this),
            });
        }
        against
    }

    /// Whether that attempt was accepted; nothing without a verdict.
    fn verdict_of(&self, task: &Name, configuration: &Name, turn: u32) -> Option<bool> {
        let slot = Slot {
            task: task.clone(),
            configuration: configuration.clone(),
            turn,
        };
        self.end_of(&slot).and_then(|ended| verdict(&ended.end))
    }

    fn left_open(&self, under_way: bool) -> Vec<LeftOpen> {
        // What the attempt under way holds back can be left once it has ended.
        let last = self.attempts().last();
        let is_held_back = under_way && last.is_some_and(|one| one.ended.is_none());
        let is_out_of_money = !is_held_back && matches!(self.next(), Next::NoMoney(_));
        self.asked()
            .filter_map(|slot| {
                let why = match self.end_of(&slot).map(|ended| &ended.end) {
                    Some(End::Accepted | End::NotAccepted { .. }) => return None,
                    Some(End::Environment { why }) => WhyOpen::Environment(why.clone()),
                    Some(End::Undetermined { why }) => WhyOpen::Undetermined(why.clone()),
                    Some(End::Stopped) | None => self.why_not_made(&slot, is_out_of_money),
                };
                Some(LeftOpen { slot, why })
            })
            .collect()
    }

    fn why_not_made(&self, slot: &Slot, is_out_of_money: bool) -> WhyOpen {
        let last = self.attempts().iter().rfind(|one| one.slot == *slot);
        match last.map(|one| one.ended.is_some()) {
            Some(false) => WhyOpen::NoEnd,
            Some(true) | None if is_out_of_money => WhyOpen::NoMoney,
            Some(true) => WhyOpen::Stopped,
            None => WhyOpen::Waiting,
        }
    }
}

/// How the attempts of one configuration at one task went.
#[derive(Debug, Clone, Copy, Default)]
struct Tally {
    accepted: usize,
    open: usize,
}

impl Tally {
    fn add(&mut self, verdict: Option<bool>) {
        match verdict {
            Some(true) => self.accepted += 1,
            Some(false) => {}
            None => self.open += 1,
        }
    }
}

fn change(first: Tally, this: Tally) -> Change {
    if first.accepted > this.accepted + this.open {
        Change::Regression
    } else if first.accepted > this.accepted {
        Change::PossibleRegression
    } else if this.accepted > first.accepted + first.open {
        Change::Improvement
    } else if this.accepted > first.accepted {
        Change::PossibleImprovement
    } else {
        Change::Same
    }
}

const fn verdict(end: &End) -> Option<bool> {
    match end {
        End::Accepted => Some(true),
        End::NotAccepted { .. } => Some(false),
        End::Environment { .. } | End::Undetermined { .. } | End::Stopped => None,
    }
}

fn cost<'a>(attempts: impl Iterator<Item = &'a Attempt>) -> Cost {
    let none = Cost {
        known: Money::default(),
        unpriced: 0,
    };
    attempts.fold(none, |sum, attempt| {
        let price = attempt.ended.as_ref().map(|ended| ended.price);
        let is_whole = matches!(price, Some(Price::Known(_)));
        Cost {
            known: sum.known.and(price.map(Price::known).unwrap_or_default()),
            unpriced: sum.unpriced + usize::from(!is_whole),
        }
    })
}

fn per_accepted(cost: Cost, accepted: usize) -> PerAccepted {
    let Some(each) = cost.known.shared_by(accepted) else {
        return PerAccepted::Unknown(NoPrice::NothingAccepted);
    };
    if cost.unpriced == 0 {
        PerAccepted::Exactly(each)
    } else if cost.known == Money::default() {
        PerAccepted::Unknown(NoPrice::NothingPriced)
    } else {
        PerAccepted::AtLeast(each)
    }
}

fn times(took: impl Iterator<Item = Duration>) -> Option<Times> {
    let mut took: Vec<_> = took
        .map(|one| u64::try_from(one.as_millis()).unwrap_or(u64::MAX))
        .collect();
    took.sort_unstable();
    let above = took.len() / 2;
    let below = took.len().checked_sub(1)? / 2;
    Some(Times {
        shortest: *took.first()?,
        median: took.get(below)?.midpoint(*took.get(above)?),
        longest: *took.last()?,
    })
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
