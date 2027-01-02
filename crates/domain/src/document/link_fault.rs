//! What can be wrong with a link of a document.

use serde::{Deserialize, Serialize};

use super::path::DocumentPath;
use crate::statement::{ParagraphDigest, StatementState};

/// A link as it stands in a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkAt {
    /// The paragraph that has it; `None` in the metadata, and in a heading.
    pub paragraph: Option<ParagraphDigest>,
    /// The link as it is written, or the line of the metadata that is to have one.
    pub written: String,
    /// Where it begins in the text, in bytes.
    pub start: usize,
}

/// A link that does not lead to what it says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaultyLink {
    pub at: LinkAt,
    pub fault: LinkFault,
}

/// What is wrong with a link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum LinkFault {
    /// No document is called so.
    NoDocument,
    /// The document was removed, and lay there last.
    Removed { path: DocumentPath },
    /// Several documents are called so: these, and so many more.
    Ambiguous {
        paths: Vec<DocumentPath>,
        more: usize,
    },
    /// The document has no such heading or label.
    NoPlace { path: DocumentPath },
    /// The document says that another one took its place, and not which one.
    NoSuccessor,
    /// The one that took its place does not link to it.
    NoLinkBack { path: DocumentPath },
}

impl LinkFault {
    /// Where a statement stands that rests on the link.
    pub const fn state(&self) -> StatementState {
        match self {
            Self::NoDocument
            | Self::Removed { .. }
            | Self::NoPlace { .. }
            | Self::NoSuccessor
            | Self::NoLinkBack { .. } => StatementState::Broken,
            Self::Ambiguous { .. } => StatementState::Uncertain,
        }
    }
}
