//! What is sent when a snapshot is published, how a publication moves on, and what becomes of it.

mod archive;
mod catalogue;
mod cursor;
#[cfg(test)]
mod cursor_tests;
mod fault;
#[cfg(test)]
mod fault_tests;
mod manifest;
#[cfg(test)]
mod manifest_tests;
mod pack;
#[cfg(test)]
mod pack_tests;
mod parts;
#[cfg(test)]
mod parts_tests;
mod rows;
mod state;
#[cfg(test)]
mod state_tests;
mod target;
#[cfg(test)]
mod target_tests;
mod vectors;

pub use archive::{ArchiveError, MOST_OPEN, SnapshotArchive, SnapshotReads};
pub use catalogue::{
    AskedKind, Checked, Generation, Moment, Move, PATIENCE_SECONDS, Publication, PublicationId,
    Published, PublisherId, Receipt, Retention, ShelfRetention, SnapshotRef, Swept, TargetState,
};
pub use cursor::{EndMark, PackCursor, PartMark, Passed, WitnessMark};
pub use fault::{Fault, Faults, MOST_TOLD};
pub use manifest::{
    AnnouncementRefused, Arrived, MOST_FILES, MOST_LISTED_PACKS, MOST_PACKS,
    MOST_PUBLICATION_BYTES, Manifest, NewPublication, Requirements,
};
pub use pack::{
    Fill, MOST_PACK_BYTES, MOST_SENT_BYTES, Pack, PackError, PackKind, PackRows, PackSummary,
    USUAL_PACK_BYTES,
};
pub use parts::{FactsPart, JoinRefused, MOST_PART_BYTES, MOST_PARTS, PartText, TextPart};
pub use rows::{
    BindingRow, CoveredEntry, FactsEnd, FileEntry, ObservationRow, Speaker, WitnessRow,
};
pub use state::{PublicationState, Refusal, StateRefused};
pub use target::{Held, Pointer, PointerMoved, Target, outlived};
pub use vectors::{DeclarationVectors, VectorSet, VisitVector};
