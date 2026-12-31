//! What programs outside said beside the graph.

use serde::{Deserialize, Serialize};

use super::{Address, Location};
use crate::adapter::Operation;
use crate::names::AdapterId;

/// What one program answered to one operation. No relation, no count and no confidence of the answer
/// rests on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    /// The program.
    pub program: AdapterId,
    /// Its version.
    pub version: String,
    /// What it was asked for.
    pub operation: SaidOperation,
    /// The definition that it was asked about; none when it was asked the question itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<Address>,
    /// The places that it named, as far as the view has them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<Location>,
    /// The text that it gave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// An operation whose result stands beside the graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaidOperation {
    /// What fulfils the definition.
    Implementations,
    /// What depends on the definition.
    Consumers,
    /// A text about the code.
    Overview,
    /// An operation this version does not know.
    #[serde(other)]
    Other,
}

impl SaidOperation {
    /// The operation as a program is asked for it; none for one that this version does not know.
    pub const fn operation(self) -> Option<Operation> {
        match self {
            Self::Implementations => Some(Operation::Implementations),
            Self::Consumers => Some(Operation::Consumers),
            Self::Overview => Some(Operation::Overview),
            Self::Other => None,
        }
    }

    /// The operation as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Implementations => "implementations",
            Self::Consumers => "consumers",
            Self::Overview => "overview",
            Self::Other => "something this version has no words for",
        }
    }
}
