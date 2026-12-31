//! Errors on their way to the caller of the archive.

use std::io;

use yw_code_model::publication::{
    AnnouncementRefused, ArchiveError, PackError, PointerMoved, StateRefused,
};

use crate::error::StoreError;

/// What ended a call. It takes the errors of the database too, which the error of the port knows
/// nothing of.
pub(crate) struct Failed(pub(crate) ArchiveError);

pub(crate) type Outcome<T> = Result<T, Failed>;

impl From<Failed> for ArchiveError {
    fn from(Failed(error): Failed) -> Self {
        error
    }
}

impl From<ArchiveError> for Failed {
    fn from(error: ArchiveError) -> Self {
        Self(error)
    }
}

impl From<StoreError> for Failed {
    fn from(error: StoreError) -> Self {
        Self(error.into())
    }
}

impl From<rusqlite::Error> for Failed {
    fn from(error: rusqlite::Error) -> Self {
        StoreError::from(error).into()
    }
}

/// A text that was kept can only be unreadable when somebody else wrote it.
impl From<io::Error> for Failed {
    fn from(error: io::Error) -> Self {
        Self(ArchiveError::Damaged(Box::new(error)))
    }
}

impl From<PackError> for Failed {
    fn from(error: PackError) -> Self {
        Self(error.into())
    }
}

impl From<StateRefused> for Failed {
    fn from(error: StateRefused) -> Self {
        Self(error.into())
    }
}

impl From<AnnouncementRefused> for Failed {
    fn from(error: AnnouncementRefused) -> Self {
        Self(error.into())
    }
}

impl From<PointerMoved> for Failed {
    fn from(error: PointerMoved) -> Self {
        Self(error.into())
    }
}

impl From<StoreError> for ArchiveError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Busy => Self::Busy,
            StoreError::NoView => Self::NoSnapshot,
            StoreError::Damaged(cause) => Self::Damaged(cause),
            StoreError::Cursor => Self::Cursor,
            StoreError::Pack(error) => Self::Pack(error),
            other @ (StoreError::Moved
            | StoreError::OtherShelf
            | StoreError::NewerLayout { .. }
            | StoreError::Packs
            | StoreError::Link
            | StoreError::File(_)
            | StoreError::Database(_)
            | StoreError::Source(_)
            | StoreError::Language(_)
            | StoreError::Extract { .. }
            | StoreError::Facts { .. }) => Self::Unavailable(Box::new(other)),
        }
    }
}
