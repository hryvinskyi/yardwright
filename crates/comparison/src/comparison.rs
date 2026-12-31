//! A plan, what was found of its tasks, and the attempts made so far.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::attempt::{Attempt, End, Ended, Slot};
use crate::money::Money;
use crate::plan::{Name, Plan};

/// What a look at a task found before anything was spent on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fitness {
    /// Its checks refuse the state before the work, and accept a solution that is known.
    Proven,
    /// Its checks refuse the state before the work. Nobody showed them a solution.
    Unproven,
    /// It says nothing of any configuration, and none does it.
    Unfit {
        /// What is wrong with it.
        why: String,
    },
}

/// What is to be done now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// This attempt is made.
    Make(Slot),
    /// This attempt would come, and the money that is left does not reach for all it may cost.
    NoMoney(Slot),
    /// Every attempt was made.
    Nothing,
}

/// Why a record does not belong to a comparison.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NotRecorded {
    /// The plan has no such task.
    #[error("the comparison has no task `{0}`")]
    NoSuchTask(Name),
    /// Nobody looked at the task.
    #[error("nothing is recorded of the task `{0}`")]
    TaskNotLookedAt(Name),
    /// The plan does not ask for the attempt, or the task is left out.
    #[error("attempt {0} is none that the comparison asks for")]
    NotAsked(u32),
    /// Two attempts have one number.
    #[error("two attempts have the number {0}")]
    NumberTwice(u32),
    /// What the attempt was to show is known from an earlier one.
    #[error("attempt {0} was made although an earlier one had ended")]
    MadeAgain(u32),
    /// No attempt with the number is under way.
    #[error("no attempt {0} is under way")]
    NotUnderWay(u32),
}

/// A plan, what was found of its tasks, and the attempts made so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    plan: Plan,
    fitness: BTreeMap<Name, Fitness>,
    attempts: Vec<Attempt>,
}

impl Comparison {
    /// `plan` with what was found of each task, and the `attempts` that are on record, in any
    /// order.
    ///
    /// # Errors
    /// [`NotRecorded`] when a task was not looked at, and for a record that the plan has no place
    /// for.
    pub fn of(
        plan: Plan,
        fitness: BTreeMap<Name, Fitness>,
        mut attempts: Vec<Attempt>,
    ) -> Result<Self, NotRecorded> {
        if let Some(stranger) = fitness.keys().find(|task| !plan.tasks().contains(task)) {
            return Err(NotRecorded::NoSuchTask(stranger.clone()));
        }
        if let Some(task) = plan.tasks().iter().find(|task| !fitness.contains_key(task)) {
            return Err(NotRecorded::TaskNotLookedAt(task.clone()));
        }
        attempts.sort_by_key(|attempt| attempt.number);
        let mut comparison = Self {
            plan,
            fitness,
            attempts: Vec::new(),
        };
        let mut numbers = BTreeSet::new();
        for attempt in attempts {
            if !numbers.insert(attempt.number) {
                return Err(NotRecorded::NumberTwice(attempt.number));
            }
            if !comparison.plan.has(&attempt.slot) || comparison.leaves_out(&attempt.slot.task) {
                return Err(NotRecorded::NotAsked(attempt.number));
            }
            if comparison.end_of(&attempt.slot).is_some() {
                return Err(NotRecorded::MadeAgain(attempt.number));
            }
            comparison.attempts.push(attempt);
        }
        Ok(comparison)
    }

    /// What is compared.
    pub const fn plan(&self) -> &Plan {
        &self.plan
    }

    /// What was found of the tasks.
    pub const fn fitness(&self) -> &BTreeMap<Name, Fitness> {
        &self.fitness
    }

    /// The attempts so far, by their numbers.
    pub fn attempts(&self) -> &[Attempt] {
        &self.attempts
    }

    /// The money that no attempt has taken.
    pub fn money_left(&self) -> Money {
        let taken = self
            .attempts
            .iter()
            .fold(Money::default(), |sum, attempt| sum.and(attempt.counted()));
        self.plan.budget().less(taken)
    }

    /// What is to be done now. An attempt that a person stopped, or whose maker was cut off, comes
    /// again. The first one that the money does not reach for ends the comparison, also where a
    /// later one would cost less: the cheaper configuration would else have more attempts than the
    /// others.
    pub fn next(&self) -> Next {
        let Some(slot) = self.open().next() else {
            return Next::Nothing;
        };
        let fits = self
            .plan
            .limit_of(&slot.configuration)
            .is_some_and(|limit| limit <= self.money_left());
        if fits {
            Next::Make(slot)
        } else {
            Next::NoMoney(slot)
        }
    }

    /// Begins the attempt that comes next. It is to be written down before it spends anything.
    pub fn begin(&mut self) -> Option<&Attempt> {
        let Next::Make(slot) = self.next() else {
            return None;
        };
        let limit = self.plan.limit_of(&slot.configuration)?;
        let last = self.attempts.last().map_or(0, |attempt| attempt.number);
        self.attempts.push(Attempt {
            number: last.saturating_add(1),
            slot,
            limit,
            ended: None,
        });
        self.attempts.last()
    }

    /// Writes down how the attempt under way ended.
    ///
    /// # Errors
    /// [`NotRecorded::NotUnderWay`] when `number` is not the last attempt, or has ended.
    pub fn end(&mut self, number: u32, ended: Ended) -> Result<&Attempt, NotRecorded> {
        match self.attempts.last_mut() {
            Some(attempt) if attempt.number == number && attempt.ended.is_none() => {
                attempt.ended = Some(ended);
                Ok(attempt)
            }
            Some(_) | None => Err(NotRecorded::NotUnderWay(number)),
        }
    }

    /// Whether no configuration does `task`.
    pub(crate) fn leaves_out(&self, task: &Name) -> bool {
        matches!(self.fitness.get(task), Some(Fitness::Unfit { .. }) | None)
    }

    /// The attempts that the plan asks for on the tasks that are done, in their order.
    pub(crate) fn asked(&self) -> impl Iterator<Item = Slot> + '_ {
        self.plan
            .slots()
            .filter(|slot| !self.leaves_out(&slot.task))
    }

    /// Those of them whose end is still to be found out.
    pub(crate) fn open(&self) -> impl Iterator<Item = Slot> + '_ {
        self.asked().filter(|slot| self.end_of(slot).is_none())
    }

    /// How the attempt `slot` ended for good.
    pub(crate) fn end_of(&self, slot: &Slot) -> Option<&Ended> {
        self.attempts
            .iter()
            .filter(|attempt| attempt.slot == *slot)
            .filter_map(|attempt| attempt.ended.as_ref())
            .find(|ended| ended.end != End::Stopped)
    }
}

#[cfg(test)]
#[path = "comparison_tests.rs"]
mod tests;
