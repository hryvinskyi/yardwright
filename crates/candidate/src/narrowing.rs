//! Which changes cause a failure together: a search by halves, and the proof that none of what it finds
//! can be spared.

use crate::attempts::{Attempts, Halt};
use crate::composition::Places;
use crate::examining::{Found, Removal, Stopped};
use crate::trial::{Failure, Judged, Outcome, Purpose, Trials};

/// Looks for the smallest changes that show a failure which all of them show.
pub(crate) struct Narrowing<'n, 'a, T> {
    attempts: &'n mut Attempts<'a, T>,
    failure: &'n Failure,
    /// Changes that show it: the fewest so far.
    fewest: Places,
}

/// What came of it.
pub(crate) enum Narrowed {
    /// Changes that show the failure.
    Found(Found),
    /// The changes that were found showed it once, and not when they were tried again.
    Unsteady(Places),
}

impl<'n, 'a, T: Trials> Narrowing<'n, 'a, T> {
    /// Looks among all changes of the candidate for those that show `failure`.
    pub(crate) fn new(attempts: &'n mut Attempts<'a, T>, failure: &'n Failure) -> Self {
        let fewest = attempts.candidate().all();
        Self {
            attempts,
            failure,
            fewest,
        }
    }

    /// Finds them, as far as the trials reach.
    pub(crate) fn find(mut self) -> Result<Narrowed, T::Error> {
        match self.look() {
            Ok(Some(Judged::There)) => Ok(Narrowed::Found(self.found(true, None))),
            Ok(Some(Judged::Gone | Judged::Unclear)) => Ok(Narrowed::Unsteady(self.fewest)),
            Ok(None) => Ok(Narrowed::Found(self.found(false, None))),
            Err(Halt::Stopped(why)) => Ok(Narrowed::Found(self.stop(why))),
            Err(Halt::Failed(error)) => Err(error),
        }
    }

    /// What is known when no more is tried because of `why`.
    pub(crate) fn stop(self, why: Stopped) -> Found {
        let comes_back = self.is_known_twice();
        self.found(comes_back, Some(why))
    }

    fn found(self, comes_back: bool, stopped: Option<Stopped>) -> Found {
        let candidate = self.attempts.candidate();
        Found {
            changes: candidate.names(&self.fewest),
            needed: candidate.names(&candidate.needed_in(&self.fewest)),
            comes_back,
            unproven: self.unproven(),
            stopped,
        }
    }

    /// What the last trial of the fewest changes says of the failure.
    fn look(&mut self) -> Result<Option<Judged>, Halt<T::Error>> {
        self.search()?;
        self.prove()?;
        self.comes_back()
    }

    /// Takes the shortest beginning of the order that shows the failure. Its last change is one of those
    /// looked for: it stays with all that it needs, and the next is looked for among those before it, until
    /// those that stay show the failure by themselves.
    ///
    /// A trial that says nothing leads on as if the failure was gone. That can make the result larger than
    /// it has to be and never wrong, because only changes that showed the failure are ever taken.
    fn search(&mut self) -> Result<(), Halt<T::Error>> {
        let candidate = self.attempts.candidate();
        let mut kept = Places::new();
        if let Failure::Conflict { change } = self.failure {
            let place = candidate.place_of(change);
            self.fewest = self
                .fewest
                .iter()
                .copied()
                .filter(|one| Some(*one) <= place)
                .collect();
            kept.extend(
                place
                    .into_iter()
                    .flat_map(|place| candidate.with_needs(place)),
            );
        }
        while kept != self.fewest {
            if self.judge(&kept)? == Judged::There {
                self.fewest = kept;
                break;
            }
            let open: Vec<usize> = self.fewest.difference(&kept).copied().collect();
            let (mut without, mut with) = (0, open.len());
            while with - without > 1 {
                let middle = without + (with - without) / 2;
                let beginning = kept
                    .iter()
                    .chain(open.iter().take(middle))
                    .copied()
                    .collect();
                if self.judge(&beginning)? == Judged::There {
                    self.fewest = beginning;
                    with = middle;
                } else {
                    without = middle;
                }
            }
            kept.extend(
                open.get(without)
                    .into_iter()
                    .flat_map(|last| candidate.with_needs(*last)),
            );
        }
        Ok(())
    }

    /// Tries the changes without each of them, and goes on with fewer where the failure is still there.
    fn prove(&mut self) -> Result<(), Halt<T::Error>> {
        let candidate = self.attempts.candidate();
        let mut places = self.fewest.clone().into_iter();
        while let Some(place) = places.next() {
            let rest = candidate.without(&self.fewest, place);
            if self.judge(&rest)? == Judged::There {
                self.fewest = rest;
                places = self.fewest.clone().into_iter();
            }
        }
        Ok(())
    }

    /// Whether the failure comes back when what was found is tried once more, and nothing when the trial
    /// had no answer.
    fn comes_back(&mut self) -> Result<Option<Judged>, Halt<T::Error>> {
        if self.is_known_twice() {
            return Ok(Some(Judged::There));
        }
        let outcome = self.attempts.run(&self.fewest, Purpose::FoundAgain)?;
        Ok(match outcome {
            Outcome::NoAnswer { .. } => None,
            Outcome::Ran { .. } | Outcome::Joined { .. } | Outcome::Conflict { .. } => {
                Some(self.failure.judge(&outcome))
            }
        })
    }

    /// Whether what was found needs no other trial: git joins the same changes the same way every time,
    /// and all changes together were tried twice before the search.
    fn is_known_twice(&self) -> bool {
        match self.failure {
            Failure::Conflict { .. } => true,
            Failure::Step { .. } => self
                .attempts
                .known(&self.fewest, Purpose::WholeAgain)
                .is_some(),
        }
    }

    /// The changes that nothing shows to be needed for the failure.
    fn unproven(&self) -> Vec<Removal> {
        let candidate = self.attempts.candidate();
        let removals = self.fewest.iter().filter_map(|place| {
            let rest = candidate.without(&self.fewest, *place);
            if self.is_out_of_reach(&rest) {
                return None;
            }
            let trial = self.attempts.known(&rest, Purpose::Narrowing);
            let is_proven =
                trial.is_some_and(|trial| self.failure.judge(&trial.outcome) == Judged::Gone);
            (!is_proven).then(|| Removal {
                without: candidate.names(&self.fewest.difference(&rest).copied().collect()),
                trial: trial.map(|trial| trial.number),
            })
        });
        removals.collect()
    }

    fn judge(&mut self, places: &Places) -> Result<Judged, Halt<T::Error>> {
        if self.is_out_of_reach(places) {
            return Ok(Judged::Gone);
        }
        let outcome = match self.failure {
            Failure::Conflict { .. } => self.attempts.join(places)?,
            Failure::Step { .. } => self.attempts.run(places, Purpose::Narrowing)?,
        };
        Ok(self.failure.judge(&outcome))
    }

    /// Whether the failure cannot be there because the change that does not join is not.
    fn is_out_of_reach(&self, places: &Places) -> bool {
        match self.failure {
            Failure::Conflict { change } => {
                let place = self.attempts.candidate().place_of(change);
                place.is_none_or(|place| !places.contains(&place))
            }
            Failure::Step { .. } => false,
        }
    }
}
