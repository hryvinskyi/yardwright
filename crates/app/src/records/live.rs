//! What is kept of a document into which several people write at the same time.

use time::OffsetDateTime;

use yw_domain::ids::{MemberId, VersionId};

/// Where what is kept of such a document stands. Two that are equal have the same state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveMark {
    /// Which beginning of the joint text it goes back to. Nothing that was written into another one fits.
    pub lineage: u64,
    /// The version whose text the state has.
    pub through: VersionId,
    /// The number of the last edit that is in the state.
    pub gathered: u64,
    /// The number under which yw itself wrote into the state last; 0 when it wrote nothing.
    pub writer: u64,
}

/// A joint text, as the programs of those who write into it know it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveState {
    /// Where it stands.
    pub mark: LiveMark,
    /// The text with all that is known of it, in the form of [`JointTexts`](crate::ports::JointTexts).
    pub state: Vec<u8>,
}

/// Something that was written and is in no version yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveEdit {
    /// Its number among those of the document, which never comes again in the same lineage.
    pub number: u64,
    /// Who wrote it.
    pub by: MemberId,
    /// When it was stored.
    pub at: OffsetDateTime,
    /// The change.
    pub change: Vec<u8>,
}

/// From when on the edits of a document are to become a version: one of these is enough.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveDue {
    /// Nothing was written since then.
    pub quiet_since: OffsetDateTime,
    /// The first of them was written by then.
    pub begun_by: OffsetDateTime,
    /// There are more of them.
    pub more_than: u64,
    /// They take more bytes.
    pub longer_than: u64,
}
