//! The one text of the facts of a file, by whose digest they are found.

use thiserror::Error;

use super::{FactsError, FileFacts};
use crate::digest::{Digest, EncodeError};
use crate::publication::{FactsPart, JoinRefused};

/// The facts of one file as one text. The same facts give the same text on every machine, in
/// whatever order they were gathered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanonicalFacts {
    text: String,
    digest: Digest,
}

/// Why a kept text gives no facts.
#[derive(Debug, Error)]
pub enum FactsRefused {
    /// The text is not that of facts, or of facts of another version.
    #[error("the facts of a file cannot be read")]
    Unreadable(#[from] serde_json::Error),
    /// The facts do not hold together.
    #[error("the facts of a file do not hold together: {0}")]
    Broken(#[from] FactsError),
    /// The facts have another text than this one, so its digest is not theirs.
    #[error("the facts of a file are not written as they have to be")]
    NotCanonical,
}

impl FileFacts {
    /// The text of the facts, with its digest. It leaves out the words of a file of which nothing else
    /// was read.
    ///
    /// # Errors
    /// [`EncodeError`] when the facts cannot be written as JSON.
    pub fn canonical(&self) -> Result<CanonicalFacts, EncodeError> {
        let mut facts = self.clone();
        // The order of these says nothing. That of declarations and references gives them their ids.
        facts.children.sort_unstable();
        facts.imports.sort_unstable();
        facts.locals.sort_unstable();
        facts.gaps.sort_unstable();
        if facts.unread.is_some() {
            facts.words.clear();
        }
        facts.words.sort_unstable();
        Ok(CanonicalFacts::read(serde_json::to_string(&facts)?))
    }
}

impl CanonicalFacts {
    /// Takes a text that was kept. Nothing is known of it but its digest until
    /// [`CanonicalFacts::facts`] reads it.
    pub fn read(text: String) -> Self {
        let digest = Digest::of(text.as_bytes());
        Self { text, digest }
    }

    /// The text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The digest of the facts.
    pub const fn digest(&self) -> Digest {
        self.digest
    }

    /// The facts, after they were checked.
    ///
    /// # Errors
    /// [`FactsRefused`] when the text is not exactly what [`FileFacts::canonical`] writes for facts
    /// that hold together.
    pub fn facts(&self) -> Result<FileFacts, FactsRefused> {
        let facts: FileFacts = serde_json::from_str(&self.text)?;
        facts.check()?;
        let written = facts.canonical().map_err(|EncodeError(error)| error)?;
        if written.digest != self.digest {
            return Err(FactsRefused::NotCanonical);
        }
        Ok(facts)
    }

    /// The text in parts that are small enough to be sent.
    pub fn parts(&self) -> Vec<FactsPart> {
        FactsPart::cut(self.digest, &self.text)
    }

    /// Puts the parts of one text together, in whatever order they came.
    ///
    /// # Errors
    /// [`JoinRefused`] when they are not all the parts of one text with the digest they name.
    pub fn join(parts: &[FactsPart]) -> Result<Self, JoinRefused> {
        FactsPart::join(parts).map(|(digest, text)| Self { text, digest })
    }
}
