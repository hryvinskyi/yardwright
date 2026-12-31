//! Why the graph of a checkout could not do what it was asked.

use std::path::PathBuf;

use thiserror::Error;
use yw_code_engine::EngineError;
use yw_code_languages::ExtractError;
use yw_code_model::answer::ContinuationRefused;
use yw_code_model::names::RelativePath;
use yw_code_model::place::Place;
use yw_code_store::{SourceError, StoreError};

use crate::mismatch::Mismatch;

/// Why the graph of a checkout could not do what it was asked.
#[derive(Debug, Error)]
pub enum Error {
    /// There is no checkout, or Git does not answer.
    #[error("Open a readable Git checkout and try again.")]
    Git,
    /// The checkout has no such commit.
    #[error("Choose a commit that exists in this checkout.")]
    Revision,
    /// The staging area holds the sides of a merge.
    #[error("Resolve unmerged files before reading the staging area.")]
    Unmerged,
    /// The commit is there and the text of one of its files is not, as in a partial clone.
    #[error("Git does not hold every file of the selected commit here. Fetch them and try again.")]
    ObjectMissing,
    /// The files or the commit are not those that the work began with.
    #[error("The files or the selected revision changed during indexing. Retry the request.")]
    Moved,
    /// A file could not be read.
    #[error("Could not read the selected files or write the local cache.")]
    Io(#[from] std::io::Error),
    /// The cache holds what nobody can read.
    #[error("The local code index is damaged. Delete {} and try again.", .0.display())]
    Damaged(PathBuf),
    /// The cache could not be used.
    #[error("The local code index cannot be used: {0}.")]
    Store(#[source] StoreError),
    /// A file has no facts at all.
    #[error("The code parser could not finish this file.")]
    Parser(#[from] ExtractError),
    /// The question has no answer.
    #[error("The question could not be answered: {0}.")]
    Question(#[from] EngineError),
    /// The view has no such place.
    #[error("There is no line {} with a column {} in {path}.", .place.line, .place.column)]
    Place {
        /// The file.
        path: RelativePath,
        /// The place that was asked for.
        place: Place,
    },
    /// What a build or its tests handed over is not what its manifest says, or not of this code.
    #[error("Nothing was taken in: {0}.")]
    Artifact(Mismatch),
    /// The list of citations cannot be read.
    #[error("Supply a JSON list of up to 4096 code references with an id, path, symbol and part.")]
    Anchors,
}

impl Error {
    /// Why an answer cannot be gone on with, when that is what the question failed by.
    pub const fn continuation(&self) -> Option<ContinuationRefused> {
        if let Self::Question(EngineError::Continuation(refused)) = self {
            Some(*refused)
        } else {
            None
        }
    }
}

/// What a graph gives, or why it does not.
pub type Result<T> = std::result::Result<T, Error>;

impl From<Mismatch> for Error {
    fn from(mismatch: Mismatch) -> Self {
        Self::Artifact(mismatch)
    }
}

impl From<Error> for SourceError {
    fn from(error: Error) -> Self {
        if matches!(error, Error::Moved) {
            return Self::Moved;
        }
        Self::Unreadable(Box::new(error))
    }
}
