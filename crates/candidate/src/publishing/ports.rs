//! What a publication is made through, and what each side of it answers.

use crate::change::Revision;

/// The program that brings a candidate to whoever gets it, and knows what became of that. It is told the
/// same key every time, and does nothing twice for it.
pub trait Outside {
    /// Asks for the candidate to go out, or for what was begun to be finished.
    fn publish(&mut self) -> Requested;

    /// Only looks at what became of it.
    fn published(&mut self) -> Seen;
}

/// What the program answers when it is asked to publish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Requested {
    /// The request was accepted. That is not yet a version that works.
    Taken {
        /// Where the request can be found.
        reference: String,
    },
    /// It will not do it, and nothing was done.
    Refused {
        /// Its words.
        reason: String,
    },
    /// No answer, or none that can be read or trusted. Something may have been done.
    Unknown {
        /// What was wrong with it, for a person to read.
        why: String,
    },
}

/// What the program sees of a publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seen {
    /// Nothing was ever asked for.
    Absent,
    /// It was begun and is not being worked on; asking once more finishes it.
    Begun {
        /// Its words.
        reason: String,
    },
    /// The request was accepted, and the version does not work yet.
    Taken {
        /// Where the request can be found.
        reference: String,
    },
    /// A version works there.
    Live {
        /// The version.
        version: String,
        /// The commit it was made from, where the program knows it.
        commit: Option<Revision>,
    },
    /// It did not work out.
    Failed {
        /// Its words.
        reason: String,
    },
    /// No answer, or none that can be read or trusted.
    Unknown {
        /// What was wrong with it, for a person to read.
        why: String,
    },
}

/// Whether what was approved is still what the project would let out.
pub trait Same {
    /// Compares the two anew.
    fn compare(&mut self) -> Sameness;
}

/// What a comparison with what was approved came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sameness {
    /// Nothing differs.
    Same,
    /// Something does.
    Changed {
        /// Each difference, for a person to read.
        what: Vec<String>,
    },
    /// It could not be compared.
    Unknown {
        /// Why, for a person to read.
        why: String,
    },
}

/// The record that every process which may publish shares. It alone counts the time of a request, so that
/// no two clocks are compared.
pub trait Ledger {
    /// What it says of a call that it refused or did not answer.
    type Error;

    /// Takes the right to lead this publication, and tells how far it came before.
    ///
    /// # Errors
    /// [`LedgerError`]
    fn begin(&mut self) -> Result<Standing, LedgerError<Self::Error>>;

    /// How far the publication came.
    ///
    /// # Errors
    /// [`LedgerError`]
    fn standing(&mut self) -> Result<Standing, LedgerError<Self::Error>>;

    /// Records that the program is about to be asked to publish, once.
    ///
    /// # Errors
    /// [`LedgerError`]. After silence the request may be recorded all the same.
    fn ask(&mut self) -> Result<Asking, LedgerError<Self::Error>>;

    /// Records what became of the publication. The same fact may come twice.
    ///
    /// # Errors
    /// [`LedgerError`]
    fn record(&mut self, fact: &Fact) -> Result<(), LedgerError<Self::Error>>;
}

/// Why a call of a [`Ledger`] came to nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerError<E> {
    /// It does not allow it: another process leads, a right was lost, the way to publish is another.
    Refused(E),
    /// It did not answer.
    Silent(E),
}

/// How far a publication came, as recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// No request is recorded.
    Unasked,
    /// A request is, and not what became of it.
    Asked {
        /// For how many seconds the program that was asked may still be at work. Until none are left, that
        /// nothing is seen outside proves nothing.
        seconds_left: u64,
    },
    /// The request was accepted.
    Taken,
}

/// What a [`Ledger`] says to one more request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asking {
    /// It is recorded, and the program may be asked now.
    Allowed,
    /// The one before it may still be at work.
    NotYet {
        /// For how many seconds.
        seconds_left: u64,
    },
}

/// What became of a publication, for the record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fact {
    /// Nothing was done, though a request was recorded: it was looked for after the request's time.
    Absent,
    /// It was begun outside, and no request is recorded.
    Begun {
        /// The program's words.
        reason: String,
    },
    /// The request was accepted.
    Taken {
        /// Where it can be found.
        reference: String,
    },
    /// It ended.
    Ended(End),
}

/// How a publication ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// The version works.
    Live {
        /// The version.
        version: String,
        /// Whether the program named the approved commit; otherwise it named none.
        names_commit: bool,
    },
    /// It did not work out.
    Failed(Fault),
    /// The program refused, and nothing was done.
    Refused {
        /// Its words.
        reason: String,
    },
}

/// Why a publication did not work out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// The program says so.
    Said {
        /// Its words.
        reason: String,
    },
    /// What works there was made from another commit than the approved one.
    OtherCommit {
        /// The version that works there.
        version: String,
        /// Its commit.
        commit: Revision,
    },
}

/// The time between two looks.
pub trait Pauses {
    /// Waits so many seconds. Fewer when a person asks to stop meanwhile, or when the time that the version
    /// has to work is over before that.
    fn wait(&mut self, seconds: u64);

    /// Whether a person asked to stop.
    fn is_stopped(&self) -> bool;

    /// Whether the version had all the time it may take to work.
    fn is_time_up(&self) -> bool;
}
