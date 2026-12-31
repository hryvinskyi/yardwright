//! The trials of one candidate: those that are known, and how many more there may be.

use crate::composition::{Candidate, Joined, Places};
use crate::examining::Stopped;
use crate::trial::{Ahead, Attempt, Failure, Judged, Outcome, Purpose, Tree, Trial, Trials};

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

/// Those of `known` that tell something of the changes. One that had no answer does not. Nor does one that
/// ended with a program missing whose cause is looked for, unless a trial of the base started that program: by
/// now the machine may have it too. Do not keep the others beside a newer trial, which may have found the
/// program there: together they would tell of two machines.
pub fn still_telling(known: Vec<Trial>) -> Vec<Trial> {
    let mut whole = known.iter().filter(|trial| trial.purpose == Purpose::Whole);
    let failure = whole.find_map(|trial| Failure::first_of(&trial.outcome));
    let missing = failure.filter(Failure::is_a_missing_program);
    let missing = missing.filter(|missing| {
        let mut of_the_base = known.iter().filter(|trial| trial.changes.is_empty());
        !of_the_base.any(|trial| missing.is_started_in(&trial.outcome))
    });
    let is_telling = |trial: &Trial| match &trial.outcome {
        Outcome::NoAnswer { .. } => false,
        Outcome::Ran { .. } | Outcome::Joined { .. } | Outcome::Conflict { .. } => {
            let missing = missing.as_ref();
            missing.is_none_or(|missing| missing.judge(&trial.outcome) != Judged::There)
        }
    };
    known.into_iter().filter(is_telling).collect()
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
    /// Up to `left` more trials with commands beside those `known` that are [`still_telling`].
    pub(crate) fn new(
        candidate: &'a Candidate,
        trials: &'a mut T,
        known: Vec<Trial>,
        left: u32,
    ) -> Self {
        Self {
            candidate,
            trials,
            ended: still_telling(known),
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

    /// The last one that ended.
    pub(crate) fn last(&self) -> Option<&Trial> {
        self.ended.last()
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
