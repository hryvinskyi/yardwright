//! The versions of a document: who wrote each, why it came and what it holds.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use super::path::DocumentPath;
use crate::ids::{ConflictId, DocumentId, MemberId, VersionId};
use crate::member::DisplayName;
use crate::run::RunKey;
use crate::text::{is_sha256, string_value};

/// The SHA-256 of a text or a file, in 64 lowercase hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ContentDigest(String);

/// Why a text is no digest of a content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a digest of a content is 64 lowercase hexadecimal digits")]
pub struct ContentDigestError;

impl ContentDigest {
    /// Parses a digest.
    ///
    /// # Errors
    /// [`ContentDigestError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, ContentDigestError> {
        if is_sha256(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ContentDigestError)
        }
    }

    /// The digest that these bytes are.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        let mut digest = String::with_capacity(64);
        for byte in bytes {
            let _ = write!(digest, "{byte:02x}");
        }
        Self(digest)
    }

    /// The bytes that the digits say.
    pub fn to_bytes(&self) -> [u8; 32] {
        let mut digits = self.0.bytes().map(|digit| match digit {
            b'0'..=b'9' => digit - b'0',
            letter => letter - b'a' + 10,
        });
        let mut next = move || digits.next().unwrap_or(0);
        std::array::from_fn(|_| next() * 16 + next())
    }
}

string_value!(ContentDigest, ContentDigestError);

/// Who wrote something into a document.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentAuthor {
    /// A member of the project, or an agent of theirs.
    Member(MemberId),
    /// Somebody who is no member, by the name that the document came with.
    Name(DisplayName),
}

/// Why a version came to be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VersionCause {
    /// The document was written as a whole.
    Written,
    /// Some of its paragraphs were changed by themselves.
    Edited,
    /// Its authors had it open at the same time and wrote into it.
    Live,
    /// It got another path.
    Moved,
    /// Its links got the new paths of other documents.
    LinksRewritten {
        /// The documents that moved.
        of: BTreeSet<DocumentId>,
    },
    /// It was removed.
    Removed,
    /// It was brought back after it had been removed.
    Restored,
    /// It got back what it held in an earlier version.
    WentBack {
        /// That version.
        to: VersionId,
    },
    /// The other edition of a conflict was put into it.
    Settled {
        /// The conflict.
        conflict: ConflictId,
    },
}

/// What a document was from one change to the next. Only an admin's erasing changes a version, and it takes no
/// more than what the version held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentVersion {
    /// Its id.
    pub id: VersionId,
    /// The document.
    pub document: DocumentId,
    /// The version before it; `None` for the first one.
    pub previous: Option<VersionId>,
    /// Where the document lay.
    pub path: DocumentPath,
    /// Who wrote it. Nobody, when yw rewrote links for a person who has left the project.
    pub authors: Vec<DocumentAuthor>,
    /// The run whose agent wrote it.
    pub run: Option<RunKey>,
    /// Why it came to be.
    pub cause: VersionCause,
    /// When it was written, which for a version that came with its history can be before the one it follows.
    pub at: OffsetDateTime,
    /// What it holds; `None` once an admin erased that.
    pub content: Option<ContentDigest>,
    /// How many bytes it holds, or held.
    pub size: u64,
    /// Whether the text came with other ends of lines, or with a mark of the order of its bytes.
    pub was_straightened: bool,
}
