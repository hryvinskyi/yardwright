//! The documents of a project as the routes answer them.

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::error::ShownParagraph;
use yw_app::use_cases::{
    ChangeOutcome, DocumentAsOf, DocumentChange, DocumentPlace, Naming, Signature, SignedConflict,
    SignedVersion,
};
use yw_domain::document::{
    ConflictEnd, ConflictState, ContentDigest, Document, DocumentConflict, DocumentKind,
    DocumentPath, Editions, VersionCause,
};
use yw_domain::handle::Handle;
use yw_domain::ids::{ConflictId, DocumentId, VersionId};
use yw_domain::member::DisplayName;
use yw_domain::run::RunKey;
use yw_notes::ParagraphKind;

/// A paragraph of a note, with all that a change of it has to name.
#[derive(Debug, Serialize)]
pub struct ParagraphView<'p> {
    /// The digest of what it says, whatever its lines and spaces are.
    pub fingerprint: String,
    /// The titles above it, from the outer one.
    pub headings: &'p [String],
    /// Which one it is of those that say the same under the same headings, the first being 0.
    pub nth: usize,
    /// What it is: `text`, `item`, `table`, `code`, `quote`, `footnote` or `html`.
    pub kind: &'static str,
    /// Its text.
    pub text: &'p str,
}

impl<'p> ParagraphView<'p> {
    /// The view of a paragraph.
    pub fn of(paragraph: &'p ShownParagraph) -> Self {
        Self {
            fingerprint: paragraph.fingerprint.to_string(),
            headings: &paragraph.headings,
            nth: paragraph.nth,
            kind: kind(paragraph.kind),
            text: &paragraph.text,
        }
    }
}

const fn kind(kind: ParagraphKind) -> &'static str {
    match kind {
        ParagraphKind::Text => "text",
        ParagraphKind::Item => "item",
        ParagraphKind::Table => "table",
        ParagraphKind::Code => "code",
        ParagraphKind::Quote => "quote",
        ParagraphKind::Footnote => "footnote",
        ParagraphKind::Html => "html",
    }
}

/// Whoever wrote something.
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SignatureView {
    /// A member, by their handle.
    Member(Handle),
    /// Somebody who is no member, by the name they go by.
    Name(DisplayName),
}

impl SignatureView {
    fn of_all(signatures: Vec<Signature>) -> Vec<Self> {
        let views = signatures.into_iter().map(|signature| match signature {
            Signature::Member(handle) => Self::Member(handle),
            Signature::Name(name) => Self::Name(name),
        });
        views.collect()
    }
}

/// A document as it is now, without its content.
#[derive(Debug, Serialize)]
pub struct DocumentView {
    /// Its id, which stays when it moves.
    pub id: DocumentId,
    /// Where it lies; where it lay last, for one that is removed.
    pub path: DocumentPath,
    /// What it is: `note` or `file`.
    pub kind: &'static str,
    /// Its latest version.
    pub version: VersionId,
    /// When it was removed; left out of one that is there.
    #[serde(
        serialize_with = "time::serde::rfc3339::option::serialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub removed_at: Option<OffsetDateTime>,
}

impl DocumentView {
    /// The view of a document.
    pub fn of(document: Document) -> Self {
        Self {
            kind: match document.path.kind() {
                DocumentKind::Note => "note",
                DocumentKind::File => "file",
            },
            id: document.id,
            path: document.path,
            version: document.head,
            removed_at: document.removed_at,
        }
    }
}

/// A version of a document, without its content.
#[derive(Debug, Serialize)]
pub struct VersionView {
    /// Its id. A later version, of any document, has a higher one.
    pub id: VersionId,
    /// The version before it; left out of the first one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<VersionId>,
    /// Where the document lay.
    pub path: DocumentPath,
    /// Who wrote it; nobody, when yw rewrote links for a person who has left the project.
    pub authors: Vec<SignatureView>,
    /// The run whose agent wrote it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<RunKey>,
    /// Why it came to be.
    pub cause: VersionCause,
    /// When it was written.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
    /// The SHA-256 of what it holds; left out once an admin erased that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<ContentDigest>,
    /// How many bytes it holds, or held.
    pub size: u64,
    /// Whether it came with other ends of lines, or with a mark of the order of bytes, and is kept without them.
    pub straightened: bool,
}

impl VersionView {
    /// The view of a version.
    pub fn of(signed: SignedVersion) -> Self {
        let SignedVersion { version, authors } = signed;
        Self {
            id: version.id,
            previous: version.previous,
            path: version.path,
            authors: SignatureView::of_all(authors),
            run: version.run,
            cause: version.cause,
            at: version.at,
            sha256: version.content,
            size: version.size,
            straightened: version.was_straightened,
        }
    }
}

/// A document in one of its versions.
#[derive(Debug, Serialize)]
pub struct DocumentAsOfView {
    /// The document as it is now.
    pub document: DocumentView,
    /// The version.
    pub shown: VersionView,
}

impl DocumentAsOfView {
    /// The view of a document in a version.
    pub fn of(at: DocumentAsOf) -> Self {
        Self {
            document: DocumentView::of(at.document),
            shown: VersionView::of(at.shown),
        }
    }
}

/// A conflict: an edition that is not in the document, as somebody else had changed the same place.
#[derive(Debug, Serialize)]
pub struct ConflictView {
    /// Its id.
    pub id: ConflictId,
    /// The document.
    pub document: DocumentId,
    /// The version that the edition was made from.
    pub from: VersionId,
    /// The version whose place it stands against.
    pub against: VersionId,
    /// The run whose agent made the edition.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<RunKey>,
    /// When it was made.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
    /// The editions, while it is open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editions: Option<Editions>,
    /// How it ended: `taken` or `dropped`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<ConflictEnd>,
    /// When it ended.
    #[serde(
        serialize_with = "time::serde::rfc3339::option::serialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub settled_at: Option<OffsetDateTime>,
}

impl ConflictView {
    /// The view of a conflict.
    pub fn of(conflict: DocumentConflict) -> Self {
        let (editions, end, settled_at) = match conflict.state {
            ConflictState::Open(editions) => (Some(editions), None, None),
            ConflictState::Settled { end, at, .. } => (None, Some(end), Some(at)),
        };
        Self {
            id: conflict.id,
            document: conflict.document,
            from: conflict.from,
            against: conflict.against,
            run: conflict.run,
            at: conflict.at,
            editions,
            end,
            settled_at,
        }
    }
}

/// A conflict in a list, with the names of those in it.
#[derive(Debug, Serialize)]
pub struct ListedConflictView {
    /// The conflict.
    #[serde(flatten)]
    pub conflict: ConflictView,
    /// Where its document lies.
    pub path: DocumentPath,
    /// Who made the edition.
    pub authors: Vec<SignatureView>,
    /// Who settled it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settled_by: Option<Handle>,
}

impl ListedConflictView {
    /// The view of a conflict with these names.
    pub fn of(signed: SignedConflict) -> Self {
        Self {
            conflict: ConflictView::of(signed.conflict),
            path: signed.path,
            authors: SignatureView::of_all(signed.authors),
            settled_by: signed.settled_by,
        }
    }
}

/// A document and where it lies.
#[derive(Debug, Serialize)]
pub struct PlaceView {
    /// The document.
    pub id: DocumentId,
    /// Where it lies.
    pub path: DocumentPath,
}

impl PlaceView {
    /// The views of several documents, in their order.
    pub fn of_all(places: Vec<DocumentPlace>) -> Vec<Self> {
        places.into_iter().map(Self::of).collect()
    }

    fn of(place: DocumentPlace) -> Self {
        let DocumentPlace { id, path } = place;
        Self { id, path }
    }
}

/// Whose a name is besides the document that got or lost it.
#[derive(Debug, Serialize)]
pub struct NamingView {
    /// The other documents with the name.
    pub others: Vec<PlaceView>,
    /// The document to which a link leads that says the name alone; `null` when it can mean several or none.
    pub leads_to: Option<PlaceView>,
    /// The documents to which the path or the name belonged once, and that have another one now.
    pub before: Vec<PlaceView>,
}

impl NamingView {
    fn of(naming: Naming) -> Self {
        Self {
            others: PlaceView::of_all(naming.others),
            leads_to: naming.leads_to.map(PlaceView::of),
            before: PlaceView::of_all(naming.before),
        }
    }
}

/// What became of a change of a document.
#[derive(Debug, Serialize)]
pub struct ChangeView {
    /// The document as it is now.
    pub document: DocumentView,
    /// The version that was its latest once the change was made.
    pub version: VersionId,
    /// What was done: `written`, `unchanged`, or `existing` when the same request had come before.
    pub outcome: &'static str,
    /// What was not put into the document, as somebody else had changed the same place.
    pub conflicts: Vec<ConflictView>,
    /// Whose the name is that the document got with the change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub naming: Option<NamingView>,
    /// Whose the name is that the document lost with the change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_name: Option<NamingView>,
}

impl ChangeView {
    /// The view of a change.
    pub fn of(change: DocumentChange) -> Self {
        Self {
            document: DocumentView::of(change.document),
            version: change.version,
            outcome: match change.outcome {
                ChangeOutcome::Written => "written",
                ChangeOutcome::Unchanged => "unchanged",
                ChangeOutcome::Existing => "existing",
            },
            conflicts: change.conflicts.into_iter().map(ConflictView::of).collect(),
            naming: change.naming.map(NamingView::of),
            left_name: change.left_name.map(NamingView::of),
        }
    }
}
