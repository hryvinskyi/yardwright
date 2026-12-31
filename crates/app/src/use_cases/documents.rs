//! The documents of a project: written as a whole, changed by their paragraphs, and what two people made of
//! one place settled.

mod conflicts;
mod content;
mod desk;
mod editing;
mod finding;
mod sending;
#[cfg(test)]
mod testing;
mod writing;

use yw_domain::document::{Document, DocumentConflict, DocumentPath};
use yw_domain::ids::{DocumentId, VersionId};

pub use conflicts::{SettleConflictInput, SettleDocumentConflict};
pub use editing::{EditDocument, EditDocumentInput};
pub use writing::{WriteDocument, WriteDocumentInput};

/// What became of a change of a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentChange {
    /// The document as it is now.
    pub document: Document,
    /// The version that was its latest once the change was made.
    pub version: VersionId,
    /// What was done.
    pub outcome: ChangeOutcome,
    /// What was not put into the document, as somebody else had changed the same place.
    pub conflicts: Vec<DocumentConflict>,
    /// Who else has or had the name, for a document that got it with the change.
    pub naming: Option<Naming>,
}

/// What a change did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangeOutcome {
    /// The document got a version.
    Written,
    /// The document stays as it was: it held this already, or all of it is in the conflicts.
    Unchanged,
    /// The same request had come before, and nothing was done for this one.
    Existing,
}

/// A document and where it lies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentPlace {
    /// The document.
    pub id: DocumentId,
    /// Where it lies.
    pub path: DocumentPath,
}

/// Whose a name is that a document got.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Naming {
    /// The other documents with the name.
    pub others: Vec<DocumentPlace>,
    /// The document to which a link leads that says the name alone; `None` when it can mean several.
    pub leads_to: Option<DocumentPlace>,
    /// The documents to which the path or the name belonged once, and that have another one now.
    pub before: Vec<DocumentPlace>,
}
