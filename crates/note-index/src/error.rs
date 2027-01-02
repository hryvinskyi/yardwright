//! Why the index could not do its work.

use rusqlite::ErrorCode;
use thiserror::Error;

/// Why the index could not do its work. What was asked for did not happen, not even in part.
#[derive(Debug, Error)]
pub enum IndexError {
    /// Another writer held the index for too long.
    #[error("the index is in use; try again")]
    Busy,
    /// Something stands at the path that is no file of its own.
    #[error("the path of the index is a link")]
    Link,
    /// The file holds something else than an index.
    #[error("the file holds something else than an index of notes, and is left as it is")]
    Foreign,
    /// What is kept cannot be understood.
    #[error("the index is damaged and has to be built anew")]
    Damaged(#[source] rusqlite::Error),
    /// A place in a text that the index cannot count to.
    #[error("the text is too long for the index")]
    TooLong,
    /// The file or its directory cannot be used.
    #[error("the file of the index cannot be used")]
    File(#[from] std::io::Error),
    /// The database failed in another way.
    #[error("the index cannot be read or written")]
    Database(#[source] rusqlite::Error),
}

impl From<rusqlite::Error> for IndexError {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::Busy,
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => Self::Damaged(error),
            Some(_) | None => Self::Database(error),
        }
    }
}
