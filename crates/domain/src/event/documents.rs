//! What the events of a project's documents tell.

use serde::{Deserialize, Serialize};

use crate::document::{DocumentAuthor, DocumentPath, VersionCause};
use crate::ids::{ConflictId, DocumentId, MemberId, VersionId};
use crate::run::RunKey;

/// A document got a version, or a conflict of it appeared or was settled without one. Holds nothing of what
/// the document says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentChanged {
    /// The document.
    pub document: DocumentId,
    /// Where it lies; where it lay last, for one that is removed.
    pub path: DocumentPath,
    /// Where it lay before, when it moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<DocumentPath>,
    /// Its latest version.
    pub version: VersionId,
    /// Why that version came to be; `None` when it was there before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<VersionCause>,
    /// Whose doing it is.
    pub authors: Vec<DocumentAuthor>,
    /// The run whose agent did it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunKey>,
    /// The conflicts that appeared.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub opened: Vec<ConflictId>,
    /// The conflicts that were settled.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settled: Vec<ConflictId>,
}

impl DocumentChanged {
    /// The member who did it; `None` for several, for somebody who is no member, and for the links that yw
    /// rewrote by itself.
    pub const fn done_by(&self) -> Option<MemberId> {
        if let Some(VersionCause::LinksRewritten { .. }) = self.cause {
            return None;
        }
        match self.authors.as_slice() {
            [DocumentAuthor::Member(member)] => Some(*member),
            [DocumentAuthor::Name(_)] | [] | [_, _, ..] => None,
        }
    }

    /// The members among those whose doing it is.
    pub(super) fn members(&self) -> impl Iterator<Item = MemberId> {
        self.authors.iter().filter_map(|author| match author {
            DocumentAuthor::Member(member) => Some(*member),
            DocumentAuthor::Name(_) => None,
        })
    }
}

#[cfg(test)]
#[path = "documents_tests.rs"]
mod tests;
