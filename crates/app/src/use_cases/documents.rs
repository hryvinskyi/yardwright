//! The documents of a project: read, written as a whole, changed by their paragraphs, moved, removed and brought back,
//! with the links between them, and what two people made of one place settled.

mod admission;
mod arriving;
mod conflicts;
mod content;
mod desk;
mod editing;
mod erasing;
mod finding;
mod link_faults;
mod links;
mod live;
mod looking;
mod meaning;
mod merging;
mod moving;
mod reading;
mod rejoining;
mod removing;
mod restoring;
mod rewriting;
mod sending;
mod statements;
#[cfg(test)]
mod testing;
mod writing;

use yw_domain::document::{Document, DocumentConflict, DocumentPath};
use yw_domain::ids::{DocumentId, VersionId};

pub use conflicts::{SettleConflictInput, SettleDocumentConflict};
pub use editing::{EditDocument, EditDocumentInput};
pub use erasing::{EraseDocumentTexts, EraseDocumentTextsInput, ErasedTexts};
pub use link_faults::{LinksLookedAt, PlaceAsked, Surroundings};
pub use live::{
    Confirmed, GatherLiveDocuments, Held, Joined, LiveDocument, LiveLook, LivePerson, LiveRefused,
    LiveTickets, LiveWriting, RejoinBase, WriteLive,
};
pub use looking::{KnowledgeReader, NoteAt, OpenKnowledge};
pub use moving::{MoveDocument, MoveDocumentInput};
pub use reading::{
    DocumentAsOf, DocumentFacts, DocumentHistory, DocumentParagraphs, Portion, ReadDocuments,
    Signature, SignedConflict, SignedVersion,
};
pub use rejoining::{MadeFrom, RejoinDocument, RejoinDocumentInput};
pub use removing::{RemoveDocument, RemoveDocumentInput};
pub use restoring::{RestoreDocument, RestoreDocumentInput, RestoredDocument};
pub use rewriting::RewriteDocumentLinks;
pub use statements::{
    ConfirmStatement, ConfirmStatementInput, KeepKnownAddresses, ListStatementChecks,
    OfferedAddress, PutChecksInForce, SeenAddress, ShownAddress, ShownCheck, StatementChecks,
};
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
    /// Whose the name is that the document got with the change.
    pub naming: Option<Naming>,
    /// Whose the name is that the document had and lost with the change.
    pub left_name: Option<Naming>,
}

impl DocumentChange {
    /// That `document` stays as it is.
    fn none(document: Document) -> Self {
        Self {
            version: document.head,
            document,
            outcome: ChangeOutcome::Unchanged,
            conflicts: Vec::new(),
            naming: None,
            left_name: None,
        }
    }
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

/// Whose a name is besides the document that got or lost it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Naming {
    /// The other documents with the name.
    pub others: Vec<DocumentPlace>,
    /// The document to which a link leads that says the name alone; `None` when it can mean several.
    pub leads_to: Option<DocumentPlace>,
    /// The documents to which the path or the name belonged once, and that have another one now.
    pub before: Vec<DocumentPlace>,
}
