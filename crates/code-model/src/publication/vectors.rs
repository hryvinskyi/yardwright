//! Where the vectors are kept by which definitions of a published snapshot are compared.

use std::ops::ControlFlow;

use super::{ArchiveError, SnapshotRef};
use crate::digest::Digest;
use crate::names::RelativePath;
use crate::reader::SymbolId;

/// The vectors of the definitions of a snapshot when none is awaited any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VectorSet {
    /// How many definitions have none because the snapshot has more than are described.
    pub left_out: u64,
}

/// What is done with one vector: the definition, the file it is in, and the numbers. It says
/// whether the next one is wanted.
pub type VisitVector<'a> = dyn FnMut(SymbolId, &RelativePath, &[f32]) -> ControlFlow<()> + 'a;

/// The vectors that a model made of the texts that describe definitions. A model is named by a
/// text, and vectors of two models are never mixed.
///
/// The vector of one text is kept once for all snapshots of a shelf, by the digest of the text. A
/// snapshot has the vectors of one model at a time, and they go with it.
pub trait DeclarationVectors: Send + Sync {
    /// The set that a model has of a snapshot; none until it is finished.
    ///
    /// # Errors
    /// [`ArchiveError::NoSnapshot`] when the snapshot is gone.
    fn set(&self, snapshot: &SnapshotRef, model: &str) -> Result<Option<VectorSet>, ArchiveError>;

    /// Keeps the vectors that were made, each by the digest of its text, and gives every definition
    /// the vector of its text. It answers the digests of which there is no vector yet, each once,
    /// in the order of the definitions.
    ///
    /// # Errors
    /// [`ArchiveError::NoSnapshot`] when the snapshot is gone.
    fn describe(
        &self,
        snapshot: &SnapshotRef,
        model: &str,
        definitions: &[(SymbolId, Digest)],
        made: &[(Digest, Vec<f32>)],
    ) -> Result<Vec<Digest>, ArchiveError>;

    /// Says that every definition that is to have a vector of the model has it. What another model
    /// made for the snapshot is let go.
    ///
    /// # Errors
    /// [`ArchiveError::NoSnapshot`] when the snapshot is gone.
    fn finish(
        &self,
        snapshot: &SnapshotRef,
        model: &str,
        set: VectorSet,
    ) -> Result<(), ArchiveError>;

    /// Shows the vectors of a finished set one after another, in the order of the definitions,
    /// until the visitor wants no more. It answers the set; without a finished one nothing is
    /// shown.
    ///
    /// # Errors
    /// [`ArchiveError::NoSnapshot`] when the snapshot is gone.
    fn visit(
        &self,
        snapshot: &SnapshotRef,
        model: &str,
        visitor: &mut VisitVector<'_>,
    ) -> Result<Option<VectorSet>, ArchiveError>;
}
