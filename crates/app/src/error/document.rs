//! Why a document is not changed.

use std::fmt;

use thiserror::Error;

use yw_domain::document::{ConflictEnd, Document, DocumentKind, DocumentPath};
use yw_domain::ids::VersionId;
use yw_notes::{Fingerprint, ParagraphKind};

/// Why a document is not changed. Nothing of the request was done.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DocumentRefused {
    /// The project keeps no documents here.
    #[error("this project has no knowledge base; an admin turns it on in the project's settings")]
    Off,
    /// The request names no version, and there is a document already.
    #[error(
        "there is a document '{path}' already, and its latest version is {version}; read it, and name the version that you change"
    )]
    Exists {
        /// Where it lies.
        path: DocumentPath,
        /// Its latest version.
        version: VersionId,
    },
    /// The document is removed.
    #[error("the document '{path}' was removed; bring it back to change it")]
    Removed {
        /// Where it lay last.
        path: DocumentPath,
        /// Its latest version.
        version: VersionId,
    },
    /// The document is a file, and only the paragraphs of a note can be changed by themselves.
    #[error("'{path}' is a file and has no paragraphs; send the whole of it")]
    NotANote {
        /// Where it lies.
        path: DocumentPath,
    },
    /// It holds more than a document of its kind may.
    #[error("{} holds at most {} MiB", kind_word(*kind), kind.most_bytes() / (1024 * 1024))]
    TooLarge {
        /// What the document is.
        kind: DocumentKind,
    },
    /// The bytes sent for a note are no text.
    #[error("a note is a text in UTF-8, and this is none")]
    NotText,
    /// The project has as many documents as it may.
    #[error(
        "the project has {} documents, as many as there may be",
        Document::MOST_IN_PROJECT
    )]
    Full,
    /// The project's files would hold more than they may.
    #[error(
        "the files of the project may hold {limit} bytes and hold {used} already; there is no room for this one"
    )]
    FilesFull {
        /// How many bytes they may hold.
        limit: u64,
        /// How many they hold.
        used: u64,
    },
    /// Something else was sent under the key.
    #[error("this key was given to another request; send this one under a key of its own")]
    KeyTaken,
    /// The version is of another document than the one that is named.
    #[error("the version {version} is of the document '{path}', and not of the one that you name")]
    VersionElsewhere {
        /// The version.
        version: VersionId,
        /// Where its document lies.
        path: DocumentPath,
    },
    /// An admin erased what the version held.
    #[error(
        "what the version {version} held was erased, so nothing can be told from it; begin with a later one"
    )]
    TextErased {
        /// The version.
        version: VersionId,
    },
    /// The new text has too little of the one that it is to replace.
    #[error(
        "{gone} of the {had} paragraphs are gone from this text; when that is meant, say that the loss is accepted"
    )]
    TextLost {
        /// How many paragraphs are gone.
        gone: usize,
        /// How many there were.
        had: usize,
    },
    /// The new text is empty, and the one that it is to replace is not.
    #[error("this text is empty; when that is meant, say that the loss is accepted")]
    AllLost,
    /// Others changed the document each time that the change was to be stored.
    #[error("others are changing the document at this moment; try again")]
    Busy,
    /// Others moved the document, or changed it, after the version that the request names.
    #[error("the document '{path}' was changed since; its latest version is {version}")]
    Outdated {
        /// Where it lies.
        path: DocumentPath,
        /// Its latest version.
        version: VersionId,
    },
    /// The document would become a note, or a file.
    #[error(
        "'{path}' is {} and stays one: the name of a note ends with .md, and that of a file does not",
        kind_word(path.kind())
    )]
    KindChanged {
        /// Where it lies.
        path: DocumentPath,
    },
    /// The document is there, so there is nothing to bring back.
    #[error(
        "the document '{path}' is not removed; move it, or name the version whose content it is to get"
    )]
    NotRemoved {
        /// Where it lies.
        path: DocumentPath,
    },
    /// The latest version of a document is never erased.
    #[error(
        "the version {version} is the latest one of its document; write another over it, and then erase this one"
    )]
    Latest {
        /// The version.
        version: VersionId,
    },
    /// Links that name the path, or the name in it, are still being rewritten.
    #[error(
        "links that say '{asked}' still mean the document '{path}' and are being rewritten; notes left: {left}"
    )]
    BeingRewritten {
        /// The path that was asked for.
        asked: DocumentPath,
        /// Where the document lies that the links mean.
        path: DocumentPath,
        /// How many notes are still to be looked through.
        left: u64,
    },
    /// Links that name the path, or the name in it, stay as they are, as no other name can stand in their place.
    #[error(
        "links in {} say '{asked}' and mean the document '{path}', and nothing else can be written in their place; change them by hand",
        listed(within)
    )]
    PathLinked {
        /// The path that was asked for.
        asked: DocumentPath,
        /// Where the document lies that the links mean.
        path: DocumentPath,
        /// Where the documents lie that have such links.
        within: Vec<DocumentPath>,
    },
    /// No paragraph is the one that a change names.
    #[error("change {}: the document has no such paragraph; it may have been changed since", edit + 1)]
    ParagraphUnknown {
        /// The number of the change, the first being 0.
        edit: usize,
        /// What stands under the headings that were named.
        there: ShownParagraphs,
    },
    /// Several paragraphs are the one that a change names.
    #[error("change {}: several paragraphs say this; name the headings above it, or its number", edit + 1)]
    ParagraphAmbiguous {
        /// The number of the change, the first being 0.
        edit: usize,
        /// These.
        there: ShownParagraphs,
    },
    /// No heading is the one that a change names.
    #[error("change {}: the document has no such heading", edit + 1)]
    HeadingUnknown {
        /// The number of the change, the first being 0.
        edit: usize,
    },
    /// Several headings are the one that a change names.
    #[error("change {}: the document has several such headings; name those above it too", edit + 1)]
    HeadingAmbiguous {
        /// The number of the change, the first being 0.
        edit: usize,
        /// The titles that lead to each of them.
        headings: Vec<Vec<String>>,
    },
    /// A change puts nothing into the document.
    #[error("change {}: it has no text; a paragraph is taken out by a change of its own", edit + 1)]
    EditEmpty {
        /// The number of the change, the first being 0.
        edit: usize,
    },
    /// Two changes are of one paragraph.
    #[error("change {}: another one is of the same paragraph; make one of them", edit + 1)]
    EditTwice {
        /// The number of the change, the first being 0.
        edit: usize,
    },
    /// The changes would make something else of the text around them.
    #[error(
        "with this text, paragraphs that it does not name would become others; look for a block of code or a comment that it does not close"
    )]
    EditSpills,
    /// The conflict is settled in the other way.
    #[error("{}", settled_sentence(*end))]
    ConflictSettled {
        /// How it was settled.
        end: ConflictEnd,
    },
    /// The place of the conflict says something else now.
    #[error(
        "that place of the document was changed after the conflict came; put the edition in by hand, and then drop the conflict"
    )]
    PlaceChanged,
}

impl DocumentRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Off => "knowledge_off",
            Self::Exists { .. } => "document_exists",
            Self::Removed { .. } => "document_removed",
            Self::NotANote { .. } => "not_a_note",
            Self::TooLarge { .. } => "document_too_large",
            Self::NotText => "not_text",
            Self::Full => "documents_full",
            Self::FilesFull { .. } => "files_full",
            Self::KeyTaken => "key_taken",
            Self::VersionElsewhere { .. } => "version_elsewhere",
            Self::TextErased { .. } => "text_erased",
            Self::TextLost { .. } | Self::AllLost => "text_lost",
            Self::Busy => "document_busy",
            Self::Outdated { .. } => "version_outdated",
            Self::KindChanged { .. } => "kind_changed",
            Self::NotRemoved { .. } => "document_not_removed",
            Self::Latest { .. } => "version_latest",
            Self::BeingRewritten { .. } => "path_being_rewritten",
            Self::PathLinked { .. } => "path_linked",
            Self::ParagraphUnknown { .. } => "paragraph_unknown",
            Self::ParagraphAmbiguous { .. } => "paragraph_ambiguous",
            Self::HeadingUnknown { .. } => "heading_unknown",
            Self::HeadingAmbiguous { .. } => "heading_ambiguous",
            Self::EditEmpty { .. } => "edit_empty",
            Self::EditTwice { .. } => "edit_twice",
            Self::EditSpills => "edit_spills",
            Self::ConflictSettled { .. } => "conflict_settled",
            Self::PlaceChanged => "place_changed",
        }
    }
}

const fn kind_word(kind: DocumentKind) -> &'static str {
    match kind {
        DocumentKind::Note => "a note",
        DocumentKind::File => "a file",
    }
}

/// The first ones of these paths, in quotes.
fn listed(paths: &[DocumentPath]) -> String {
    const MOST: usize = 5;
    let first: Vec<String> = paths
        .iter()
        .take(MOST)
        .map(|path| format!("'{path}'"))
        .collect();
    let rest = match paths.len().saturating_sub(MOST) {
        0 => "",
        _ => " and others",
    };
    format!("{}{rest}", first.join(", "))
}

const fn settled_sentence(end: ConflictEnd) -> &'static str {
    match end {
        ConflictEnd::Taken => {
            "the other edition of this conflict was put into the document already"
        }
        ConflictEnd::Dropped => "this conflict was dropped, and its other edition is gone",
    }
}

/// A paragraph as the one who changes it has to name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownParagraph {
    /// By what it is known.
    pub fingerprint: Fingerprint,
    /// The titles above it, from the outer one.
    pub headings: Vec<String>,
    /// Which one it is of those that say the same under the same headings, the first being 0.
    pub nth: usize,
    /// What it is.
    pub kind: ParagraphKind,
    /// Its text.
    pub text: String,
}

/// Some paragraphs of a document, not more than an answer holds.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ShownParagraphs {
    /// The first ones.
    pub paragraphs: Vec<ShownParagraph>,
    /// How many more there are.
    pub left_out: usize,
}

/// Counts them: what a document says goes into no log.
impl fmt::Debug for ShownParagraphs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let all = self.paragraphs.len() + self.left_out;
        write!(f, "ShownParagraphs({all})")
    }
}
