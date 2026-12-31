//! What stands around the result of every question.

use serde::{Deserialize, Serialize};

use super::{Continuation, Said};
use crate::gaps::{Gap, StopReason};
use crate::snapshot::Version;

/// Whether there is what was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Found {
    /// There is.
    Yes,
    /// There is none, and nothing was left out of the search.
    No,
    /// Several things fit, and the question has to say which one is meant.
    Ambiguous,
    /// None was found, and something was not known or not looked at. A word this version does not
    /// know is read as this one.
    #[serde(other)]
    Incomplete,
}

/// The state of the code that a question asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Requested {
    /// One known state.
    Version(Version),
    /// The words of the question, such as the name of a branch.
    Text(String),
}

/// The result of a question, with the state of the code it is about and all that limits it.
///
/// It says that there is nothing only while no gap and no limit stands in the way. This holds for an
/// answer that was received too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Received<T>", bound(deserialize = "T: Deserialize<'de>"))]
pub struct Answer<T> {
    /// The state that was asked for.
    pub requested: Requested,
    /// The state that answered.
    pub actual: Version,
    /// The published state that the answering one lies on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<Version>,
    /// The states of the other repositories that the answer read. Empty for a question to one
    /// repository.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<Version>,
    found: Found,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    gaps: Vec<Gap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stopped: Option<StopReason>,
    /// How to ask for what a limit left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<Continuation>,
    /// Whether a part of the graph is closed to the reader. It says nothing of whether that part
    /// holds anything that was asked for.
    pub restricted: bool,
    /// What programs outside said beside the graph.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub said: Vec<Said>,
    /// The result.
    pub result: T,
}

/// An answer as it arrives, before its parts are held to each other.
#[derive(Deserialize)]
struct Received<T> {
    requested: Requested,
    actual: Version,
    #[serde(default)]
    base: Option<Version>,
    #[serde(default)]
    also: Vec<Version>,
    found: Found,
    #[serde(default)]
    gaps: Vec<Gap>,
    #[serde(default)]
    stopped: Option<StopReason>,
    #[serde(default)]
    more: Option<Continuation>,
    #[serde(default)]
    restricted: bool,
    #[serde(default)]
    said: Vec<Said>,
    result: T,
}

impl<T> Answer<T> {
    /// An answer that nothing limits.
    pub const fn new(requested: Requested, actual: Version, found: Found, result: T) -> Self {
        Self {
            requested,
            actual,
            base: None,
            also: Vec::new(),
            found,
            gaps: Vec::new(),
            stopped: None,
            more: None,
            restricted: false,
            said: Vec::new(),
            result,
        }
    }

    /// Whether there is what was asked for.
    pub const fn found(&self) -> Found {
        self.found
    }

    /// What was not known within the scope of the question.
    pub fn gaps(&self) -> &[Gap] {
        &self.gaps
    }

    /// The limit that ended the search; none when it saw everything.
    pub const fn stopped(&self) -> Option<StopReason> {
        self.stopped
    }

    /// Adds what was not known within the scope of the question.
    pub fn add_gaps(&mut self, gaps: impl IntoIterator<Item = Gap>) {
        self.gaps.extend(gaps);
        self.settle();
    }

    /// Says which limit ended the search, if one did.
    pub fn stop(&mut self, reason: Option<StopReason>) {
        self.stopped = reason;
        self.settle();
    }

    /// The same answer with another form of its result.
    pub fn map<U>(self, change: impl FnOnce(T) -> U) -> Answer<U> {
        Answer {
            requested: self.requested,
            actual: self.actual,
            base: self.base,
            also: self.also,
            found: self.found,
            gaps: self.gaps,
            stopped: self.stopped,
            more: self.more,
            restricted: self.restricted,
            said: self.said,
            result: change(self.result),
        }
    }

    fn settle(&mut self) {
        if self.found == Found::No && (!self.gaps.is_empty() || self.stopped.is_some()) {
            self.found = Found::Incomplete;
        }
    }
}

impl<T> From<Received<T>> for Answer<T> {
    fn from(received: Received<T>) -> Self {
        let mut answer = Self {
            requested: received.requested,
            actual: received.actual,
            base: received.base,
            also: received.also,
            found: received.found,
            gaps: received.gaps,
            stopped: received.stopped,
            more: received.more,
            restricted: received.restricted,
            said: received.said,
            result: received.result,
        };
        answer.settle();
        answer
    }
}
