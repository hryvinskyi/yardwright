//! The answer to "which type does this have here".

use serde::{Deserialize, Serialize};

use super::Address;
use crate::evidence::{Confidence, Step};
use crate::names::RelativePath;
use crate::place::Site;

/// A place in a file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Location {
    /// The file.
    pub path: RelativePath,
    /// The place.
    pub site: Site,
}

/// The types that a value may have at one place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeAnswer {
    /// The place.
    pub at: Location,
    /// The types it may have there, the absence of a value among them.
    pub variants: Vec<Variant>,
    /// The steps that all variants share. When the types refer to each other in a circle, these are
    /// the ones that were proven before it closed.
    pub steps: Vec<Step>,
}

/// One of the types that a value may have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variant {
    /// The type as a person reads it; `null` for the absence of a value.
    pub name: String,
    /// The declaration of the type, when the graph holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<Address>,
    /// How sure it is that the value can have this type.
    pub confidence: Confidence,
    /// The steps that lead to this type alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step>,
}
