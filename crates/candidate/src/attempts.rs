//! The trials of one candidate: those that are known, and how many more there may be.

use std::collections::BTreeSet;

use crate::composition::{Candidate, Joined, Places};
use crate::examining::Stopped;
use crate::trial::{Ahead, Attempt, Outcome, Purpose, StepEnd, Tree, Trial, Trials};

/// How many trials in a row may stay without an answer. More of them would tell of the machine and not
/// of the changes.
const SILENT: u32 = 2;

/// Why there is no outcome.
pub(crate) enum Halt<E> {
    /// No more is to be tried, and what is known stands.
    Stopped(Stopped),
    /// No more can be tried.
    Failed(E),
}

impl<E> From<E> for Halt<E> {
    fn from(error: E) -> Self {
        Self::Failed(error)
    }
}

/// Those of `known` that tell something of the changes. One that had no answer does not, nor does one that
/// lacked a program which the base lacked too: by now the machine may have it.
fn telling(known: Vec<Trial>) -> Vec<Trial> {
    let lacking = |trial: &Trial| -> BTreeSet<String> {
        match &trial.outcome {
            Outcome::Ran { steps, .. } => {
                let lacking = steps.iter().filter(|step| step.end == StepEnd::NotStarted);
                lacking.map(|step| step.step.clone()).collect()
            }
            Outcome::Joined { .. } | Outcome::Conflict { .. } | Outcome::NoAnswer { .. } => {
                BTreeSet::new()
            }
        }
    };
    let on_base = known.iter().filter(|trial| trial.changes.is_empty());
    let on_base: BTreeSet<String> = on_base.flat_map(lacking).collect();
    let telling = known.into_iter().filter(|trial| {
        !matches!(trial.outcome, Outcome::NoAnswer { .. }) && lacking(trial).is_disjoint(&on_base)
    });
    telling.collect()
}

/// Makes the trials of a candidate, each only once.
pub(crate) struct Attempts<'a, T> {
    candidate: &'a Candidate,
    trials: &'a mut T,
    ended: Vec<Trial>,
    left: u32,
    silent: u32,
    is_first: bool,
}

impl<'a, T: Trials> Attempts<'a, T> {
    /// Up to `left` more trials with commands beside those `known`, of which the ones that tell nothing of
    /// the changes are forgotten.
    pub(crate) fn new(
        candidate: &'a Candidate,
        trials: &'a mut T,
        known: Vec<Trial>,
        left: u32,
    ) -> Self {
        Self {
            candidate,
            trials,
            ended: telling(known),
            left,
            silent: 0,
            is_first: true,
        }
    }

    /// The candidate.
    pub(crate) const fn candidate(&self) -> &'a Candidate {
        self.candidate
    }

    /// All trials that ended.
    pub(crate) fn into_ended(self) -> Vec<Trial> {
        self.ended
    }

    /// Tells how much narrowing may take.
    pub(crate) fn tell_ahead(&mut self) {
        let ahead = Ahead::among(self.candidate.changes().len(), self.left);
        self.trials.narrows(&ahead);
    }

    /// The trial that tells of the changes at `places` for `purpose`, if it was made.
    pub(crate) fn known(&self, places: &Places, purpose: Purpose) -> Option<&Trial> {
        let changes = self.candidate.at(places);
        let mut ended = self.ended.iter();
        ended.find(|trial| trial.answers(&changes, purpose))
    }

    /// How the commands end on the changes at `places`.
    pub(crate) fn run(
        &mut self,
        places: &Places,
        purpose: Purpose,
    ) -> Result<Outcome, Halt<T::Error>> {
        if let Some(known) = self.known(places, purpose) {
            return Ok(known.outcome.clone());
        }
        if self.left == 0 {
            return Err(Halt::Stopped(Stopped::Trials));
        }
        let tree = match purpose {
            Purpose::WholeAgain | Purpose::Base | Purpose::FoundAgain => Tree::Clean,
            Purpose::Whole | Purpose::Narrowing
                if self.is_first || self.candidate.scenario().is_clean() =>
            {
                Tree::Clean
            }
            Purpose::Whole | Purpose::Narrowing => Tree::Used,
        };
        let outcome = self.make(places, purpose, tree, T::run)?;
        if !matches!(outcome, Outcome::Conflict { .. }) {
            self.left -= 1;
            self.is_first = false;
        }
        if !matches!(outcome, Outcome::NoAnswer { .. }) {
            self.silent = 0;
            return Ok(outcome);
        }
        self.silent += 1;
        if self.trials.is_time_up() {
            Err(Halt::Stopped(Stopped::Time))
        } else if self.silent == SILENT {
            Err(Halt::Stopped(Stopped::NoAnswers))
        } else {
            Ok(outcome)
        }
    }

    /// Whether the changes at `places` join.
    pub(crate) fn join(&mut self, places: &Places) -> Result<Outcome, Halt<T::Error>> {
        if let Some(known) = self.known(places, Purpose::Narrowing) {
            return Ok(known.outcome.clone());
        }
        self.make(places, Purpose::Narrowing, Tree::Clean, T::join)
    }

    fn make(
        &mut self,
        places: &Places,
        purpose: Purpose,
        tree: Tree,
        ask: impl FnOnce(&mut T, &Attempt<'_>) -> Result<Outcome, T::Error>,
    ) -> Result<Outcome, Halt<T::Error>> {
        if self.trials.is_time_up() {
            return Err(Halt::Stopped(Stopped::Time));
        }
        let changes: Vec<Joined> = self.candidate.at(places);
        let last = self.ended.iter().map(|trial| trial.number).max();
        let number = last.unwrap_or(0) + 1;
        let attempt = Attempt {
            number,
            changes: &changes,
            tree,
        };
        let outcome = ask(self.trials, &attempt)?;
        let trial = Trial {
            number,
            purpose,
            changes: changes.into_iter().map(|one| one.name).collect(),
            tree,
            outcome: outcome.clone(),
        };
        self.trials.keep(&trial)?;
        self.ended.push(trial);
        Ok(outcome)
    }
}
