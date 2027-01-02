//! What the documents say about the code: who checks it, and what is kept of that.

mod confirming;
mod evidence;
mod listing;
mod standing;
#[cfg(test)]
mod testing;

use std::collections::BTreeSet;

use yw_domain::statement::{AddressText, ParagraphDigest};
use yw_notes::{Fingerprint, Note, Paragraph, Said};

use super::content::MARKS;
use super::finding::lacks;
use crate::error::AppError;

pub use confirming::{ConfirmStatement, ConfirmStatementInput};
pub use evidence::{OfferedAddress, SeenAddress};
pub use listing::{ListStatementChecks, ShownAddress, ShownCheck, StatementChecks};
pub use standing::{KeepKnownAddresses, PutChecksInForce};

/// The addresses of code that are written in a note, or in one paragraph of it.
pub(super) fn written_in(
    text: &str,
    note: &Note,
    paragraph: Option<&Paragraph>,
) -> BTreeSet<AddressText> {
    let meant = note.mentions.iter().filter(|mention| {
        matches!(mention.said, Said::Code(_))
            && paragraph.is_none_or(|paragraph| paragraph.span.holds(mention.span))
    });
    meant
        .filter_map(|mention| AddressText::parse(mention.span.of(text)).ok())
        .collect()
}

/// The digest of a paragraph as it is kept.
fn digest_of(fingerprint: Fingerprint) -> Result<ParagraphDigest, AppError> {
    let text = fingerprint.to_string();
    ParagraphDigest::parse(&text).map_err(|_| lacks("the digest of a paragraph", text))
}

/// Everything that a note says and names, which is kept when texts of earlier versions are erased.
pub(super) struct StillThere {
    pub(super) paragraphs: BTreeSet<ParagraphDigest>,
    pub(super) addresses: BTreeSet<AddressText>,
}

impl StillThere {
    pub(super) fn in_text(text: &str) -> Result<Self, AppError> {
        let note = Note::read(text, &MARKS);
        let paragraphs = note.paragraphs.iter();
        Ok(Self {
            addresses: written_in(text, &note, None),
            paragraphs: paragraphs
                .map(|paragraph| digest_of(paragraph.fingerprint))
                .collect::<Result<_, _>>()?,
        })
    }
}
