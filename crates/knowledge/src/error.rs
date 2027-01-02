//! Why notes could not be found or indexed.

use thiserror::Error;

use yw_app::AppError;
use yw_app::ports::{EmbedError, StoreError};
use yw_note_index::IndexError;

/// Why notes could not be found or indexed.
#[derive(Debug, Error)]
pub enum KnowledgeError {
    /// The documents do not answer, or not this member.
    #[error(transparent)]
    App(#[from] AppError),
    /// The index cannot be used.
    #[error("the index of the notes cannot be used")]
    Index(#[from] IndexError),
    /// The model failed. Only the work on the index ends by this.
    #[error("the embedding model failed")]
    Model(#[from] EmbedError),
}

impl From<StoreError> for KnowledgeError {
    fn from(error: StoreError) -> Self {
        Self::App(AppError::Store(error))
    }
}
