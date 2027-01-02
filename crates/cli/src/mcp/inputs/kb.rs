//! What the tools of the documents take.

use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;

use yw_client::api::{DocumentName, NamedParagraph, NoteEdit};
use yw_domain::document::{ConflictEnd, DocumentPath};
use yw_domain::ids::DocumentId;

use super::invalid;
use crate::failure::Failure;

/// A document: its path, such as `Decisions/Rounding.md`, or its id.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum DocumentInput {
    /// Its id.
    Id(u64),
    /// Its path, also one that it had before.
    Path(String),
}

impl DocumentInput {
    /// The document it names.
    ///
    /// # Errors
    /// A [`Failure`] naming the field for a path that no document can have.
    pub fn name(&self) -> Result<DocumentName, Failure> {
        match self {
            Self::Id(id) => Ok(DocumentName::Id(DocumentId(*id))),
            Self::Path(text) => path("document", text).map(DocumentName::Path),
        }
    }
}

/// The path that `field` gives.
///
/// # Errors
/// A [`Failure`] naming the field for a path that no document can have.
pub fn path(field: &str, text: &str) -> Result<DocumentPath, Failure> {
    DocumentPath::parse(text).map_err(|error| invalid(field, &error.to_string()))
}

/// `yw_kb_list`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KbListInput {
    /// Only the documents in this folder.
    pub folder: Option<String>,
    /// Those that are removed, instead of those that are there.
    #[serde(default)]
    pub removed: bool,
    /// The `next` of the answer before, for the ones after it.
    pub after: Option<u64>,
}

/// `yw_kb_get`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KbGetInput {
    /// The document: its path or its id.
    pub document: DocumentInput,
    /// The version to read; the latest unless given.
    pub version: Option<u64>,
    /// Answer the paragraphs of the latest version, each with its fingerprint, instead of the text.
    #[serde(default)]
    pub paragraphs: bool,
    /// How many paragraphs to leave out at the beginning, to read on.
    #[serde(default)]
    pub skip: usize,
}

/// `yw_kb_put`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KbPutInput {
    /// The note: its path, which ends with `.md`, or its id.
    pub document: DocumentInput,
    /// The whole text.
    pub text: String,
    /// The version that the text was made from; leave it out for a new note.
    pub from: Option<u64>,
    /// Let most of the text go.
    #[serde(default)]
    pub accept_loss: bool,
}

/// `yw_kb_edit`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KbEditInput {
    /// The note: its path or its id.
    pub document: DocumentInput,
    /// The changes, each of the text as it is now. All of them are made, or none.
    pub edits: Vec<KbEditStep>,
}

/// One change of a note.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum KbEditStep {
    /// Puts a text in place of a paragraph.
    Replace {
        /// The fingerprint of the paragraph.
        fingerprint: String,
        /// The headings above it, all of them or the last ones, when several paragraphs say the same.
        headings: Option<Vec<String>>,
        /// Its `nth`, when several say the same under the same headings.
        nth: Option<usize>,
        /// The text.
        text: String,
    },
    /// Takes a paragraph out.
    Remove {
        /// The fingerprint of the paragraph.
        fingerprint: String,
        /// The headings above it, all of them or the last ones, when several paragraphs say the same.
        headings: Option<Vec<String>>,
        /// Its `nth`, when several say the same under the same headings.
        nth: Option<usize>,
    },
    /// Puts a text below a paragraph.
    After {
        /// The fingerprint of the paragraph.
        fingerprint: String,
        /// The headings above it, all of them or the last ones, when several paragraphs say the same.
        headings: Option<Vec<String>>,
        /// Its `nth`, when several say the same under the same headings.
        nth: Option<usize>,
        /// The text.
        text: String,
    },
    /// Puts a text at the end of what stands right under a heading.
    Under {
        /// The headings that lead there, all of them or the last ones; none for the place above the first one.
        headings: Vec<String>,
        /// The text.
        text: String,
    },
}

impl From<KbEditStep> for NoteEdit {
    fn from(step: KbEditStep) -> Self {
        let paragraph = |fingerprint, headings, nth| NamedParagraph {
            fingerprint,
            headings,
            nth,
        };
        match step {
            KbEditStep::Replace {
                fingerprint,
                headings,
                nth,
                text,
            } => Self::Replace {
                paragraph: paragraph(fingerprint, headings, nth),
                text,
            },
            KbEditStep::Remove {
                fingerprint,
                headings,
                nth,
            } => Self::Remove {
                paragraph: paragraph(fingerprint, headings, nth),
            },
            KbEditStep::After {
                fingerprint,
                headings,
                nth,
                text,
            } => Self::After {
                paragraph: paragraph(fingerprint, headings, nth),
                text,
            },
            KbEditStep::Under { headings, text } => Self::Under { headings, text },
        }
    }
}

/// `yw_kb_history`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KbHistoryInput {
    /// The document: its path or its id.
    pub document: DocumentInput,
    /// The `next` of the answer before, for the earlier ones.
    pub before: Option<u64>,
    /// How many versions, 1 to 100; 20 unless given.
    pub limit: Option<u32>,
}

/// `yw_kb_move`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KbMoveInput {
    /// The document: its path or its id.
    pub document: DocumentInput,
    /// Where it is to lie.
    pub to: String,
    /// The latest version, as you read it.
    pub from: u64,
}

/// `yw_kb_remove`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KbRemoveInput {
    /// The document: its path or its id.
    pub document: DocumentInput,
    /// The latest version, as you read it.
    pub from: u64,
}

/// `yw_kb_restore`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KbRestoreInput {
    /// The document: its path or its id.
    pub document: DocumentInput,
    /// The latest version, as you read it.
    pub from: u64,
    /// The version whose content it is to get; what it held last unless given.
    pub version: Option<u64>,
    /// Where a removed document is to lie; where it lay last unless given.
    pub to: Option<String>,
}

/// `yw_kb_conflicts`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KbConflictsInput {
    /// Only those of this document: its path or its id.
    pub document: Option<DocumentInput>,
    /// The settled ones too.
    #[serde(default)]
    pub settled: bool,
    /// The `next` of the answer before, for the ones after it.
    pub after: Option<u64>,
}

/// `yw_kb_settle`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KbSettleInput {
    /// The conflict.
    pub conflict: u64,
    /// What becomes of its edition.
    pub end: SettleEnd,
}

/// What becomes of the edition of a conflict.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SettleEnd {
    /// It goes into the document, in place of the one that stands there.
    Taken,
    /// The document stays as it is.
    Dropped,
}

impl From<SettleEnd> for ConflictEnd {
    fn from(end: SettleEnd) -> Self {
        match end {
            SettleEnd::Taken => Self::Taken,
            SettleEnd::Dropped => Self::Dropped,
        }
    }
}
