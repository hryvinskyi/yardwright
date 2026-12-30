//! Why a use case refused or failed, each cause with a stable code.

use thiserror::Error;

use yw_app::AppError;
use yw_app::ports::{EmbedError, StoreError};
use yw_code_engine::EngineError;
use yw_code_model::answer::ContinuationRefused;
use yw_code_model::names::RelativePath;
use yw_code_model::place::Place;
use yw_code_model::publication::ArchiveError;
use yw_code_model::reader::ReadError;
use yw_code_model::snapshot::Revision;
use yw_domain::radar::BranchName;

use crate::blocking::BlockingError;

/// Why a use case refused or failed. No text of it holds a question, or the name of a repository.
#[derive(Debug, Error)]
pub enum CodeError {
    /// The member is no longer there, the project has moved away, or its records cannot be read.
    #[error(transparent)]
    App(#[from] AppError),
    /// The caller may not publish the target.
    #[error(
        "a branch is published by an admin, the importer, or the member whose live claim records it"
    )]
    MayNotPublish,
    /// There is no such repository, or the caller may not read it. Which of the two it is, is not
    /// said.
    #[error("there is no such repository")]
    NoRepository,
    /// Nothing was published of the branch.
    #[error("no snapshot of the branch '{0}' is published")]
    NoBranch(BranchName),
    /// No branch has a published generation of the revision.
    #[error("no snapshot of the revision {0} is published")]
    NoRevision(Revision),
    /// A snapshot is no longer kept, or that by which an answer found definitions by meaning is
    /// not.
    #[error("what this answer began with is no longer kept; ask again without going on")]
    ViewExpired,
    /// What the caller may read is not what it was when the answer began.
    #[error("what you may read has changed since the answer began; ask the question again")]
    ScopeChanged,
    /// The continuation is damaged or of another question.
    #[error(transparent)]
    Continuation(ContinuationRefused),
    /// The settings do not admit the texts of the repository.
    #[error("the settings of the repository keep no texts of its source")]
    TextsOff,
    /// The file has no such place.
    #[error("the file {path} has no line {line} with a column {column}", line = .place.line, column = .place.column)]
    NoSuchPlace {
        /// The file.
        path: RelativePath,
        /// The place that was asked for.
        place: Place,
    },
    /// The question could not be answered.
    #[error(transparent)]
    Engine(EngineError),
    /// The archive refused or failed.
    #[error(transparent)]
    Archive(ArchiveError),
    /// The model could not say what definitions mean.
    #[error("definitions could not be compared by meaning")]
    Model(#[from] EmbedError),
    /// So much work on the graphs is under way that no more is taken.
    #[error("the server is busy with other questions about code; try again in a moment")]
    Full,
    /// The work was given up before it came to its end.
    #[error("the work on the code graph was interrupted")]
    Interrupted,
}

impl CodeError {
    /// The cause in a stable `snake_case` form, for clients to act on.
    pub fn code(&self) -> &'static str {
        match self {
            Self::App(error) => error.code(),
            Self::MayNotPublish => "forbidden",
            Self::NoRepository => "not_found",
            Self::NoBranch(_) | Self::NoRevision(_) => "no_snapshot",
            Self::ViewExpired => "view_expired",
            Self::ScopeChanged => "scope_changed",
            Self::Continuation(_) => "invalid_continuation",
            Self::TextsOff => "texts_off",
            Self::NoSuchPlace { .. } => "no_such_place",
            Self::Engine(error) => of_engine(error),
            Self::Archive(error) => of_archive(error),
            Self::Full => "code_graph_busy",
            Self::Model(_) | Self::Interrupted => "internal",
        }
    }
}

fn of_engine(error: &EngineError) -> &'static str {
    match error {
        EngineError::Read(_) => "code_graph_unavailable",
        EngineError::Stopped(_) => "question_stopped",
        EngineError::NoSuchRepository => "not_found",
        EngineError::NoSuchReference
        | EngineError::NoSuchDeclaration
        | EngineError::NoSuchFile(_)
        | EngineError::NoSuchPlace { .. } => "no_such_place",
        EngineError::RepositoryTwice
        | EngineError::QuestionTooLong { .. }
        | EngineError::TooManyNames { .. }
        | EngineError::EmptyQuestion
        | EngineError::OutOfBounds { .. } => "invalid_question",
        EngineError::Continuation(_) => "invalid_continuation",
        EngineError::Encode(_) => "internal",
    }
}

fn of_archive(error: &ArchiveError) -> &'static str {
    match error {
        ArchiveError::Announced(_) => "invalid_publication",
        ArchiveError::TooManyOpen => "too_many_publications",
        ArchiveError::NoPublication | ArchiveError::NoGeneration => "not_found",
        ArchiveError::NoSnapshot => "view_expired",
        ArchiveError::State(_) => "publication_state",
        ArchiveError::Pack(_)
        | ArchiveError::NotAnnounced { .. }
        | ArchiveError::NotAsked { .. }
        | ArchiveError::Facts { .. }
        | ArchiveError::Text { .. }
        | ArchiveError::Cursor => "invalid_pack",
        ArchiveError::PlaceTaken { .. } => "pack_taken",
        ArchiveError::TooLarge => "publication_too_large",
        ArchiveError::Moved { .. } => "target_moved",
        ArchiveError::Busy => "code_graph_busy",
        ArchiveError::Unavailable(_) | ArchiveError::Damaged(_) => "code_graph_unavailable",
    }
}

impl From<StoreError> for CodeError {
    fn from(error: StoreError) -> Self {
        Self::App(AppError::Store(error))
    }
}

impl From<ArchiveError> for CodeError {
    fn from(error: ArchiveError) -> Self {
        match error {
            ArchiveError::NoSnapshot => Self::ViewExpired,
            other @ (ArchiveError::Announced(_)
            | ArchiveError::TooManyOpen
            | ArchiveError::NoPublication
            | ArchiveError::NoGeneration
            | ArchiveError::State(_)
            | ArchiveError::Pack(_)
            | ArchiveError::NotAnnounced { .. }
            | ArchiveError::PlaceTaken { .. }
            | ArchiveError::NotAsked { .. }
            | ArchiveError::Facts { .. }
            | ArchiveError::Text { .. }
            | ArchiveError::TooLarge
            | ArchiveError::Moved { .. }
            | ArchiveError::Cursor
            | ArchiveError::Busy
            | ArchiveError::Unavailable(_)
            | ArchiveError::Damaged(_)) => Self::Archive(other),
        }
    }
}

impl From<ReadError> for CodeError {
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::Gone => Self::ViewExpired,
            other @ (ReadError::Unavailable(_) | ReadError::Damaged(_)) => {
                Self::Engine(EngineError::Read(other))
            }
        }
    }
}

impl From<ContinuationRefused> for CodeError {
    fn from(refused: ContinuationRefused) -> Self {
        match refused {
            ContinuationRefused::Damaged | ContinuationRefused::OtherQuestion => {
                Self::Continuation(refused)
            }
            ContinuationRefused::ScopeChanged => Self::ScopeChanged,
            ContinuationRefused::SnapshotChanged => Self::ViewExpired,
        }
    }
}

impl From<EngineError> for CodeError {
    fn from(error: EngineError) -> Self {
        match error {
            EngineError::Read(error) => error.into(),
            EngineError::Continuation(refused) => refused.into(),
            EngineError::NoSuchRepository => Self::NoRepository,
            other @ (EngineError::Stopped(_)
            | EngineError::RepositoryTwice
            | EngineError::NoSuchReference
            | EngineError::NoSuchDeclaration
            | EngineError::NoSuchFile(_)
            | EngineError::NoSuchPlace { .. }
            | EngineError::QuestionTooLong { .. }
            | EngineError::TooManyNames { .. }
            | EngineError::EmptyQuestion
            | EngineError::OutOfBounds { .. }
            | EngineError::Encode(_)) => Self::Engine(other),
        }
    }
}

impl From<BlockingError> for CodeError {
    fn from(error: BlockingError) -> Self {
        match error {
            BlockingError::Full => Self::Full,
            BlockingError::Stopped => Self::Interrupted,
        }
    }
}
