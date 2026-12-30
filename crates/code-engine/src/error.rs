//! Why a question has no answer.

use thiserror::Error;
use yw_code_model::gaps::StopReason;
use yw_code_model::names::RelativePath;
use yw_code_model::reader::ReadError;

/// Why a question could not be answered at all. What an answer does not know stands in the answer.
#[derive(Debug, Error)]
pub enum EngineError {
    /// The graph could not be read.
    #[error(transparent)]
    Read(#[from] ReadError),
    /// The budget ended before the answer was there.
    #[error("the question was stopped by {}", .0.words())]
    Stopped(StopReason),
    /// The snapshot holds no such reference.
    #[error("the snapshot holds no such reference")]
    NoSuchReference,
    /// The snapshot holds no such definition.
    #[error("the snapshot holds no such definition")]
    NoSuchDeclaration,
    /// The snapshot does not hold the file.
    #[error("the snapshot does not hold the file {0}")]
    NoSuchFile(RelativePath),
    /// The file ends before the place.
    #[error("the file {path} has no byte {offset}")]
    NoSuchPlace {
        /// The file.
        path: RelativePath,
        /// The offset that was asked for.
        offset: u32,
    },
}
