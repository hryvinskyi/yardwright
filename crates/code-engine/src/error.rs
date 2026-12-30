//! Why a question has no answer.

use thiserror::Error;
use yw_code_model::answer::ContinuationRefused;
use yw_code_model::digest::EncodeError;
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
    /// The project has no snapshot of the repository that the caller may read. Which of the two it
    /// lacks, the snapshot or the right, is not said.
    #[error("there is no snapshot of this repository that can be read")]
    NoSuchRepository,
    /// Two of the graphs that one question goes through are of one repository.
    #[error("one question reads one snapshot of each repository")]
    RepositoryTwice,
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
    /// The question is longer than what is read.
    #[error("a question has at most {most} characters")]
    QuestionTooLong {
        /// The most characters.
        most: usize,
    },
    /// The question names more than is looked for.
    #[error("a question has at most {most} names")]
    TooManyNames {
        /// The most names.
        most: usize,
    },
    /// The question holds no word.
    #[error("the question names nothing")]
    EmptyQuestion,
    /// A limit is none that is admitted.
    #[error("the {what} is from {least} to {most}")]
    OutOfBounds {
        /// The limit.
        what: &'static str,
        /// Its least value.
        least: u32,
        /// Its greatest value.
        most: u32,
    },
    /// The answer cannot be gone on with.
    #[error(transparent)]
    Continuation(#[from] ContinuationRefused),
    /// The question could not be written in the form its digest is taken of.
    #[error(transparent)]
    Encode(#[from] EncodeError),
}
