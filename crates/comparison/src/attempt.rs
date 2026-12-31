//! One go at a task by one configuration, and how it ended.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::money::{Money, Price};
use crate::plan::Name;

/// Which attempt of the plan one is. The attempts of two configurations with the same task and the
/// same turn are a pair.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Slot {
    /// The task it does.
    pub task: Name,
    /// The configuration that does it.
    pub configuration: Name,
    /// Which time that is, from 1.
    pub turn: u32,
}

/// An attempt that was begun.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attempt {
    /// Its number in the comparison. One that is made again gets a new number.
    pub number: u32,
    /// Which attempt of the plan it is.
    pub slot: Slot,
    /// What it might cost when it began.
    pub limit: Money,
    /// How it ended; nothing while it is under way, and for good when whoever made it was cut off.
    pub ended: Option<Ended>,
}

impl Attempt {
    /// What it takes from the money of the comparison. A price that nobody knows whole counts as
    /// the limit at least.
    pub(crate) fn counted(&self) -> Money {
        match self.ended.as_ref().map(|ended| ended.price) {
            Some(Price::Known(price)) => price,
            Some(Price::AtLeast(known)) => known.max(self.limit),
            None => self.limit,
        }
    }
}

/// How an attempt ended, and what it took.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    /// How it ended.
    pub end: End,
    /// How long it worked.
    #[serde(with = "millis")]
    pub took: Duration,
    /// What it cost.
    pub price: Price,
}

/// How an attempt ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// The work passed the checks that whoever did it had not seen.
    Accepted,
    /// The work was refused, or there was none.
    NotAccepted {
        /// What decided that.
        by: By,
        /// The same in words.
        why: String,
    },
    /// What the attempt runs in failed, and it says nothing of the configuration.
    Environment {
        /// What failed.
        why: String,
    },
    /// Whether the configuration or what it runs in failed cannot be told.
    Undetermined {
        /// What is known.
        why: String,
    },
    /// It does not count, and is made again: a person stopped it, or what it was made from changed
    /// meanwhile.
    Stopped,
}

/// What decided that the work of an attempt is not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// The checks that whoever did the work had not seen.
    Checks,
    /// A limit of the attempt.
    Limit,
    /// The work could not go on without a person.
    Person,
    /// The configuration itself, which brought no work that could be judged.
    Itself,
}

mod millis {
    //! A length of time as whole milliseconds.

    use std::time::Duration;

    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(took: &Duration, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_u64(u64::try_from(took.as_millis()).unwrap_or(u64::MAX))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Duration, D::Error> {
        u64::deserialize(from).map(Duration::from_millis)
    }
}
