//! Why the store could not do its work.

use rusqlite::ErrorCode;
use thiserror::Error;
use yw_code_model::facts::FactsError;
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::publication::{MOST_PACKS, PackError};
use yw_code_model::reader::ReadError;

use crate::source::{ExtractError, SourceError};

type Cause = Box<dyn std::error::Error + Send + Sync>;

/// Why the store could not do its work. What was asked for did not happen, not even in part.
#[derive(Debug, Error)]
pub enum StoreError {
    /// Another process or thread held the store for too long.
    #[error("the kept graph is in use; try again")]
    Busy,
    /// The files changed while they were read.
    #[error("the files changed while they were read; try again")]
    Moved,
    /// The store does not hold the view.
    #[error("the kept graph does not hold this view")]
    NoView,
    /// The base belongs to another project or repository.
    #[error("a view takes facts only from a base of its own repository")]
    OtherShelf,
    /// The store was written by a later version of this program.
    #[error("the kept graph has layout {found} and this version knows none after {known}")]
    NewerLayout {
        /// The layout of the store.
        found: u32,
        /// The last one that is known here.
        known: u32,
    },
    /// Something stands at the path that is no file of its own.
    #[error("the path of the kept graph is a link")]
    Link,
    /// What is kept cannot be understood.
    #[error("the kept graph is damaged and has to be built anew")]
    Damaged(#[source] Cause),
    /// The file or its directory cannot be used.
    #[error("the kept graph cannot be opened")]
    File(#[from] std::io::Error),
    /// The database failed in another way.
    #[error("the kept graph cannot be read or written")]
    Database(#[source] rusqlite::Error),
    /// The files of the view cannot be read.
    #[error("the files cannot be read")]
    Source(#[source] Cause),
    /// A listed file is of a language that the extractor does not read.
    #[error("nothing reads files of the language {0}")]
    Language(Language),
    /// The extractor gave no facts of a file.
    #[error("the facts of {path} could not be made")]
    Extract {
        /// The file.
        path: RelativePath,
        /// What kept it from that.
        #[source]
        cause: ExtractError,
    },
    /// The extractor gave facts that do not hold together.
    #[error("the facts of {path} do not hold together")]
    Facts {
        /// The file.
        path: RelativePath,
        /// What does not hold.
        #[source]
        cause: FactsError,
    },
    /// The text says of no pack that it came before the next one.
    #[error("the packs cannot be gone on with from there")]
    Cursor,
    /// The view has more packs of one kind than a whole snapshot may have.
    #[error("the view cannot be sent: it has more than {MOST_PACKS} packs of one kind")]
    Packs,
    /// A row of the view fits into no pack.
    #[error("the view cannot be sent")]
    Pack(#[from] PackError),
}

impl From<SourceError> for StoreError {
    fn from(error: SourceError) -> Self {
        match error {
            SourceError::Moved => Self::Moved,
            SourceError::Unreadable(cause) => Self::Source(cause),
        }
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::Busy,
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => {
                Self::Damaged(Box::new(error))
            }
            Some(_) => Self::Database(error),
            None if is_unreadable(&error) => Self::Damaged(Box::new(error)),
            None => Self::Database(error),
        }
    }
}

/// Whether a value was read that is not what its column holds.
const fn is_unreadable(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::FromSqlConversionFailure(..)
            | rusqlite::Error::IntegralValueOutOfRange(..)
            | rusqlite::Error::InvalidColumnType(..)
            | rusqlite::Error::Utf8Error(..)
    )
}

impl From<StoreError> for ReadError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Damaged(cause) => Self::Damaged(cause),
            StoreError::NoView => Self::Gone,
            other @ (StoreError::Busy
            | StoreError::Moved
            | StoreError::OtherShelf
            | StoreError::NewerLayout { .. }
            | StoreError::Link
            | StoreError::File(_)
            | StoreError::Database(_)
            | StoreError::Source(_)
            | StoreError::Language(_)
            | StoreError::Extract { .. }
            | StoreError::Facts { .. }
            | StoreError::Cursor
            | StoreError::Packs
            | StoreError::Pack(_)) => Self::Unavailable(Box::new(other)),
        }
    }
}
