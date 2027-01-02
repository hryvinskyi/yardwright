//! What the store keeps beside the checks of statements.

use std::collections::BTreeSet;

use yw_domain::document::ContentDigest;
use yw_domain::ids::{CheckId, DocumentId, MemberId};
use yw_domain::item::SendingKey;
use yw_domain::statement::ParagraphDigest;

/// Which checks are meant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CheckFilter<'f> {
    /// Those of this document alone.
    pub document: Option<DocumentId>,
    /// Those of these paragraphs alone.
    pub paragraphs: Option<&'f BTreeSet<ParagraphDigest>>,
}

/// A request that made a check, kept so that the same one repeated makes no other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckSending {
    pub by: MemberId,
    pub key: SendingKey,
    /// The digest of all that was asked, by which another request under the same key is told.
    pub asked: ContentDigest,
    pub check: CheckId,
}
