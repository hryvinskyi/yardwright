//! How two definitions are joined.

use serde::{Deserialize, Serialize};

use super::NodeKey;
use crate::evidence::{Confidence, Evidence, Relation};
use crate::names::RelativePath;
use crate::place::Site;

/// What a link is made of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkParts {
    /// The definition that uses, holds or fulfils the other.
    pub from: NodeKey,
    /// The other definition.
    pub to: NodeKey,
    /// How the first stands to the second.
    pub relation: Relation,
    /// How sure that is.
    pub confidence: Confidence,
    /// The place that says so.
    pub at: Site,
    /// The file of the place, in the repository of `from`.
    pub path: RelativePath,
    /// What it rests on.
    pub evidence: Vec<Evidence>,
    /// How many links lead from the start of the answer to this one, itself counted.
    pub distance: u32,
}

/// How one definition is joined to another, and what says so.
///
/// It never says `calls` of a call that is not proven, nor "proven" of one that is only possible.
/// This holds for a link that was received too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "LinkParts")]
pub struct Link {
    from: NodeKey,
    to: NodeKey,
    relation: Relation,
    confidence: Confidence,
    at: Site,
    path: RelativePath,
    evidence: Vec<Evidence>,
    distance: u32,
}

impl Link {
    /// Makes a link. A call that is not proven becomes [`Relation::MayCall`], and what may be called
    /// is never [`Confidence::Proven`].
    pub fn new(parts: LinkParts) -> Self {
        let (relation, confidence) = match (parts.relation, parts.confidence) {
            (Relation::Calls, Confidence::Possible | Confidence::Observed) => {
                (Relation::MayCall, parts.confidence)
            }
            (Relation::MayCall, Confidence::Proven) => (Relation::MayCall, Confidence::Possible),
            unchanged => unchanged,
        };
        Self {
            from: parts.from,
            to: parts.to,
            relation,
            confidence,
            at: parts.at,
            path: parts.path,
            evidence: parts.evidence,
            distance: parts.distance,
        }
    }

    /// The definition that uses, holds or fulfils the other.
    pub const fn from(&self) -> &NodeKey {
        &self.from
    }

    /// The other definition.
    pub const fn to(&self) -> &NodeKey {
        &self.to
    }

    /// How the first stands to the second.
    pub const fn relation(&self) -> Relation {
        self.relation
    }

    /// How sure that is.
    pub const fn confidence(&self) -> Confidence {
        self.confidence
    }

    /// The place that says so.
    pub const fn at(&self) -> Site {
        self.at
    }

    /// The file of the place.
    pub const fn path(&self) -> &RelativePath {
        &self.path
    }

    /// What it rests on.
    pub fn evidence(&self) -> &[Evidence] {
        &self.evidence
    }

    /// How many links lead from the start of the answer to this one, itself counted.
    pub const fn distance(&self) -> u32 {
        self.distance
    }
}

impl From<LinkParts> for Link {
    fn from(parts: LinkParts) -> Self {
        Self::new(parts)
    }
}
