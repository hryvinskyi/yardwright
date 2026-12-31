//! The order in which changes are joined.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use thiserror::Error;

use crate::change::{Change, ChangeName, Needed};

/// Changes that can be joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arranged {
    /// Those to join, each after all that it needs. Where nothing decides between two, they stand as they
    /// were given.
    pub order: Vec<Change>,
    /// Those that the base holds already.
    pub in_base: Vec<Change>,
}

/// Why changes cannot be joined.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Problem {
    /// Two changes are called the same.
    #[error("two changes are called {0}")]
    Twice(ChangeName),
    /// No change is called what was to be left out.
    #[error("no change is called {0}, so it cannot be left out")]
    NotThere(ChangeName),
    /// A change needs one that is left out.
    #[error(
        "{change} needs {needs}, which is left out ({known_from}); leave {change} out as well, or neither"
    )]
    LeftOut {
        /// The change.
        change: ChangeName,
        /// The one left out.
        needs: ChangeName,
        /// Where the need is known from.
        known_from: String,
    },
    /// A change needs something that none of them brings.
    #[error("{change} needs {needs}, which none of the changes brings ({known_from})")]
    Missing {
        /// The change.
        change: ChangeName,
        /// What it needs.
        needs: String,
        /// Where the need is known from.
        known_from: String,
    },
    /// Changes need each other, each the next and the last the first.
    #[error("these changes need each other: {}", Round(.0))]
    Cycle(Vec<ChangeName>),
    /// The base holds every change, or all are left out.
    #[error(
        "there is no change to join: none is listed, the base holds them already, or they are left out"
    )]
    Nothing,
}

/// Changes that need each other, back to the first of them.
struct Round<'a>(&'a [ChangeName]);

impl fmt::Display for Round<'_> {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        for name in self.0 {
            write!(to, "{name} → ")?;
        }
        self.0.first().map_or(Ok(()), |first| write!(to, "{first}"))
    }
}

/// Orders `changes` without those `left_out`.
///
/// # Errors
/// Every [`Problem`] there is, not only the first.
pub fn arrange(
    changes: Vec<Change>,
    left_out: &BTreeSet<ChangeName>,
) -> Result<Arranged, Vec<Problem>> {
    let mut problems = named_wrong(&changes, left_out);
    let names: BTreeSet<ChangeName> = changes.iter().map(|one| one.name.clone()).collect();
    // What the base holds is there for whoever needs it, left out or not.
    let held = changes.iter().filter(|one| one.is_in_base);
    let held: BTreeSet<ChangeName> = held.map(|one| one.name.clone()).collect();
    let taken = changes
        .into_iter()
        .filter(|one| !left_out.contains(&one.name));
    let (in_base, waiting): (Vec<_>, Vec<_>) = taken.partition(|one| one.is_in_base);
    problems.extend(waiting.iter().flat_map(|one| {
        let needs = one.needs.iter();
        needs.filter_map(|need| {
            let (change, known_from) = (one.name.clone(), need.known_from.clone());
            match &need.of {
                Needed::Change(needs) if held.contains(needs) => None,
                Needed::Change(needs) if left_out.contains(needs) => Some(Problem::LeftOut {
                    change,
                    needs: needs.clone(),
                    known_from,
                }),
                Needed::Change(needs) if names.contains(needs) => None,
                Needed::Change(needs) => Some(Problem::Missing {
                    change,
                    needs: needs.to_string(),
                    known_from,
                }),
                Needed::Outside(needs) => Some(Problem::Missing {
                    change,
                    needs: needs.clone(),
                    known_from,
                }),
            }
        })
    }));
    if waiting.is_empty() && problems.is_empty() {
        problems.push(Problem::Nothing);
    }
    let (order, cycles) = in_order(waiting);
    problems.extend(cycles.into_iter().map(Problem::Cycle));
    if problems.is_empty() {
        Ok(Arranged { order, in_base })
    } else {
        Err(problems)
    }
}

/// What is wrong with the names alone.
fn named_wrong(changes: &[Change], left_out: &BTreeSet<ChangeName>) -> Vec<Problem> {
    let mut times: BTreeMap<&ChangeName, usize> = BTreeMap::new();
    for change in changes {
        *times.entry(&change.name).or_default() += 1;
    }
    let twice = times.iter().filter(|(_, times)| **times > 1);
    let twice = twice.map(|(name, _)| Problem::Twice((*name).clone()));
    let unknown = left_out.iter().filter(|name| !times.contains_key(name));
    twice
        .chain(unknown.map(|name| Problem::NotThere(name.clone())))
        .collect()
}

/// `waiting` with each change after those of them that it needs, and those that need each other.
fn in_order(mut waiting: Vec<Change>) -> (Vec<Change>, Vec<Vec<ChangeName>>) {
    let mut order = Vec::with_capacity(waiting.len());
    let mut cycles = Vec::new();
    while !waiting.is_empty() {
        let free = (0..waiting.len()).find(|at| needed_by(&waiting, *at).is_none());
        if let Some(at) = free {
            order.push(waiting.remove(at));
            continue;
        }
        let cycle = cycle_in(&waiting);
        waiting.retain(|one| !cycle.contains(&one.name));
        cycles.push(cycle);
    }
    (order, cycles)
}

/// The first change of `waiting` that the one at `at` needs.
fn needed_by(waiting: &[Change], at: usize) -> Option<usize> {
    let needs = waiting.get(at)?.needs.iter();
    let mut needs = needs.filter_map(|need| match &need.of {
        Needed::Change(name) => waiting.iter().position(|one| one.name == *name),
        Needed::Outside(_) => None,
    });
    needs.next()
}

/// Changes of `waiting` that need each other, where every one of them needs another.
fn cycle_in(waiting: &[Change]) -> Vec<ChangeName> {
    let mut walked: Vec<usize> = Vec::new();
    let mut next = Some(0);
    while let Some(at) = next {
        if let Some(from) = walked.iter().position(|one| *one == at) {
            walked.drain(..from);
            break;
        }
        walked.push(at);
        next = needed_by(waiting, at);
    }
    let names = walked.into_iter().filter_map(|at| waiting.get(at));
    names.map(|one| one.name.clone()).collect()
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
