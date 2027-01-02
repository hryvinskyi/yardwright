//! What is found in the notes of a project.

use serde::{Deserialize, Serialize};

use yw_domain::document::{DocumentPath, DocumentRole};

use super::KnownDocument;

/// The query of `GET /v1/knowledge/search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotesSearch {
    /// The question. Each line of it is another way to ask the same.
    pub q: String,
    /// Only notes that are this to the project.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<DocumentRole>,
    /// Only those below this folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<DocumentPath>,
    /// At most this many; as many as the server usually finds when `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// The notes that answer a question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundNotes {
    /// The notes, the best first.
    pub notes: Vec<FoundNote>,
    /// What was looked through.
    pub coverage: SearchCoverage,
}

/// A note that answers a question, by its best section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundNote {
    /// The note as it is now.
    pub document: KnownDocument,
    /// What it is to the project.
    pub role: DocumentRole,
    /// Whether another document took its place.
    pub superseded: bool,
    /// The headings that lead to the section, its own one last; none for what stands above the first one.
    pub headings: Vec<String>,
    /// A part of the section, with most of the words.
    pub excerpt: String,
    /// By what the section was found: `name`, `words`, `meaning`; a newer server may add others.
    pub by: Vec<String>,
    /// The headings of the next best sections of the note.
    pub also: Vec<Vec<String>>,
}

/// What was looked through, and what could not be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchCoverage {
    /// How many notes are new or were changed, and are not in the index as they are now.
    pub notes_to_come: u64,
    /// How many sections are in the index.
    pub sections: u64,
    /// How many of them are found by their words alone so far.
    pub sections_without_meaning: u64,
    /// Whether the meaning was looked for: `used`, `off`, `loading`, `failed` or `late`; a newer server may add
    /// others.
    pub meaning: String,
}

/// What is around a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelatedDocuments {
    /// The document as it is now.
    pub document: KnownDocument,
    /// What is near it.
    pub related: Vec<RelatedDocument>,
    /// Whether there may be more links than are answered.
    pub more: bool,
    /// What was looked through. A note that is to come may have links that are missing, and what is close is
    /// missing as far as the meaning is.
    pub coverage: SearchCoverage,
}

/// A document near another one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelatedDocument {
    /// The document.
    pub document: KnownDocument,
    /// Why it is answered: `links_here`, `linked_from_here`, `close`; a newer server may add others.
    pub why: Vec<String>,
}
