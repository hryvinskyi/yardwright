//! One run that leads a publication: what it does next, by what it did, what is recorded and what is seen.

use std::convert::Infallible;
use std::ops::ControlFlow::{self, Break, Continue};

use super::ports::{
    Asking, End, Fact, Fault, Ledger, LedgerError, Outside, Pauses, Requested, Same, Sameness,
    Seen, Standing,
};
use super::{Doubt, Publication};
use crate::change::Revision;

/// The seconds before each look at first, and before each one after those.
const FIRST_WAITS: [u64; 3] = [10, 20, 40];
const NEXT_WAITS: u64 = 60;
/// The seconds before each look that is to settle a doubt: a minute in all.
const DOUBT_WAITS: [u64; 3] = [10, 20, 30];
/// The seconds before the ledger is called again after it did not answer.
const RETRY_WAITS: [u64; 3] = [5, 15, 30];

/// Something that goes on, or the end of the run.
type Going<T, E> = ControlFlow<Publication<E>, T>;

/// Where the run stands.
enum Position {
    /// It asked the program for nothing. What the ledger held before the last look is what tells whether
    /// that look proves anything.
    Before(Standing),
    /// It asked the program, and what came of that is not known.
    Sent,
    /// The program accepted the request.
    Taken {
        reference: String,
        is_recorded: bool,
    },
}

pub(super) struct Leading<'a, O, S, L, P> {
    approved: &'a Revision,
    outside: &'a mut O,
    same: &'a mut S,
    ledger: &'a mut L,
    pauses: &'a mut P,
    position: Position,
    /// How many waits there were since a request was accepted, or since the run began.
    waits: usize,
    /// How many looks in a row left a doubt.
    doubts: usize,
}

impl<'a, O: Outside, S: Same, L: Ledger, P: Pauses> Leading<'a, O, S, L, P> {
    pub(super) const fn new(
        approved: &'a Revision,
        outside: &'a mut O,
        same: &'a mut S,
        ledger: &'a mut L,
        pauses: &'a mut P,
    ) -> Self {
        Self {
            approved,
            outside,
            same,
            ledger,
            pauses,
            position: Position::Before(Standing::Unasked),
            waits: 0,
            doubts: 0,
        }
    }

    /// Goes on until the run ends.
    pub(super) fn lead(&mut self) -> Going<Infallible, L::Error> {
        self.hear()?;
        self.position = Position::Before(allowed(self.ledger.begin())?);
        loop {
            let seconds = self.look()?;
            self.pauses.wait(seconds);
            self.hear()?;
            self.catch_up()?;
        }
    }

    /// Ends the run when a person asked to stop.
    fn hear(&self) -> Going<(), L::Error> {
        if self.pauses.is_stopped() {
            Break(Publication::Stopped)
        } else {
            Continue(())
        }
    }

    /// Looks at what is outside and does what follows from it. Says how long to wait before the next look.
    fn look(&mut self) -> Going<u64, L::Error> {
        self.hear()?;
        match self.outside.published() {
            Seen::Absent => self.absent(),
            Seen::Begun { reason } => self.begun(reason),
            Seen::Taken { reference } => self.taken(reference),
            Seen::Live { version, commit } => Break(self.live(version, commit)),
            Seen::Failed { reason } => Break(self.end(End::Failed(Fault::Said { reason }))),
            Seen::Unknown { why } => self.unanswered(why),
        }
    }

    /// Brings the run and the ledger to the same state before the next look.
    fn catch_up(&mut self) -> Going<(), L::Error> {
        match self.position {
            Position::Before(_) => {
                self.position = Position::Before(allowed(self.insist(L::standing))?);
                Continue(())
            }
            Position::Taken { .. } => self.keep_taken(),
            Position::Sent => Continue(()),
        }
    }

    fn absent(&mut self) -> Going<u64, L::Error> {
        match self.position {
            Position::Before(Standing::Unasked) => {}
            Position::Before(Standing::Asked { seconds_left: 0 }) => {
                allowed(self.insist(|ledger| ledger.record(&Fact::Absent)))?;
            }
            Position::Before(Standing::Asked { seconds_left }) => {
                return Continue(self.wait_within(seconds_left));
            }
            Position::Before(Standing::Taken) | Position::Sent | Position::Taken { .. } => {
                return self.doubt(Doubt::Absent);
            }
        }
        self.hear()?;
        match self.same.compare() {
            Sameness::Same => self.request(),
            Sameness::Changed { what } => Break(Publication::Outdated { what }),
            Sameness::Unknown { why } => Break(Publication::NotCompared { why }),
        }
    }

    /// What was begun is finished as it was approved, whatever changed since: half of it outside is worse.
    fn begun(&mut self, reason: String) -> Going<u64, L::Error> {
        match self.position {
            Position::Before(Standing::Unasked) => {
                let fact = Fact::Begun { reason };
                allowed(self.insist(|ledger| ledger.record(&fact)))?;
                self.request()
            }
            Position::Before(Standing::Asked { seconds_left: 0 }) => self.request(),
            Position::Before(Standing::Asked { seconds_left }) => {
                Continue(self.wait_within(seconds_left))
            }
            Position::Before(Standing::Taken) | Position::Sent | Position::Taken { .. } => {
                self.doubt(Doubt::Begun { reason })
            }
        }
    }

    /// Asks the program to publish, once the ledger allows it. No run comes here again after that: it stands
    /// at [`Position::Sent`] or [`Position::Taken`] from then on.
    fn request(&mut self) -> Going<u64, L::Error> {
        self.hear()?;
        match allowed(self.ledger.ask())? {
            Asking::Allowed => {}
            Asking::NotYet { seconds_left } => return Continue(self.wait_within(seconds_left)),
        }
        self.hear()?;
        self.position = Position::Sent;
        self.doubts = 0;
        match self.outside.publish() {
            Requested::Taken { reference } => self.taken(reference),
            Requested::Refused { reason } => Break(self.end(End::Refused { reason })),
            Requested::Unknown { why } => self.unanswered(why),
        }
    }

    fn taken(&mut self, seen: String) -> Going<u64, L::Error> {
        self.doubts = 0;
        match &mut self.position {
            Position::Taken { reference, .. } => *reference = seen,
            Position::Before(_) | Position::Sent => {
                self.waits = 0;
                self.position = Position::Taken {
                    reference: seen,
                    is_recorded: false,
                };
                self.keep_taken()?;
            }
        }
        self.wait_for_live()
    }

    /// Records that the request was accepted, unless that is recorded. Silence ends nothing: the request is
    /// outside whether the ledger knows it or not, and it is told again before the next look.
    fn keep_taken(&mut self) -> Going<(), L::Error> {
        if let Position::Taken {
            reference,
            is_recorded,
        } = &mut self.position
            && !*is_recorded
        {
            let reference = reference.clone();
            match self.ledger.record(&Fact::Taken { reference }) {
                Ok(()) => *is_recorded = true,
                Err(LedgerError::Silent(_)) => {}
                Err(LedgerError::Refused(error)) => return Break(Publication::Denied(error)),
            }
        }
        Continue(())
    }

    fn unanswered(&mut self, why: String) -> Going<u64, L::Error> {
        match self.position {
            Position::Taken { .. } => self.wait_for_live(),
            Position::Before(_) | Position::Sent => self.doubt(Doubt::NoAnswer { why }),
        }
    }

    fn wait_for_live(&mut self) -> Going<u64, L::Error> {
        match &self.position {
            Position::Taken {
                reference,
                is_recorded,
            } if self.pauses.is_time_up() => Break(Publication::NotLive {
                reference: reference.clone(),
                is_recorded: *is_recorded,
            }),
            Position::Before(_) | Position::Sent | Position::Taken { .. } => {
                Continue(self.next_wait())
            }
        }
    }

    /// The outside may show what it has a little late, so one look decides nothing.
    fn doubt(&mut self, doubt: Doubt) -> Going<u64, L::Error> {
        match DOUBT_WAITS.get(self.doubts) {
            Some(seconds) => {
                self.doubts += 1;
                Continue(*seconds)
            }
            None => Break(Publication::NotKnown(doubt)),
        }
    }

    /// The next wait, but not past the time of a request that has so many seconds left.
    fn wait_within(&mut self, seconds_left: u64) -> u64 {
        self.doubts = 0;
        self.next_wait().min(seconds_left.max(1))
    }

    fn next_wait(&mut self) -> u64 {
        let seconds = FIRST_WAITS.get(self.waits).copied().unwrap_or(NEXT_WAITS);
        self.waits += 1;
        seconds
    }

    fn live(&mut self, version: String, commit: Option<Revision>) -> Publication<L::Error> {
        self.end(match commit {
            Some(commit) if commit != *self.approved => {
                End::Failed(Fault::OtherCommit { version, commit })
            }
            named => End::Live {
                version,
                names_commit: named.is_some(),
            },
        })
    }

    /// Records how it ended, and only then says so.
    fn end(&mut self, end: End) -> Publication<L::Error> {
        let fact = Fact::Ended(end.clone());
        match self.insist(|ledger| ledger.record(&fact)) {
            Ok(()) => Publication::Ended(end),
            Err(LedgerError::Silent(error)) => Publication::Unrecorded { end, error },
            Err(LedgerError::Refused(error)) => Publication::Denied(error),
        }
    }

    /// Calls the ledger again while it is silent, a few times, or until a person asks to stop.
    fn insist<T>(
        &mut self,
        call: impl Fn(&mut L) -> Result<T, LedgerError<L::Error>>,
    ) -> Result<T, LedgerError<L::Error>> {
        for seconds in RETRY_WAITS {
            match call(self.ledger) {
                Err(LedgerError::Silent(error)) => {
                    self.pauses.wait(seconds);
                    if self.pauses.is_stopped() {
                        return Err(LedgerError::Silent(error));
                    }
                }
                answer @ (Ok(_) | Err(LedgerError::Refused(_))) => return answer,
            }
        }
        call(self.ledger)
    }
}

/// What the ledger gave, or the end of a run that cannot go on without it.
fn allowed<T, E>(answer: Result<T, LedgerError<E>>) -> Going<T, E> {
    match answer {
        Ok(given) => Continue(given),
        Err(LedgerError::Refused(error)) => Break(Publication::Denied(error)),
        Err(LedgerError::Silent(error)) => Break(Publication::NoAnswer(error)),
    }
}
