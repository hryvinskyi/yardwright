//! Why a picture of a run is not taken.

use thiserror::Error;

/// Why a picture of a run is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RunPictureRefused {
    /// The story of the run does not name it, or no longer.
    #[error("the story of the run names no such picture now")]
    NotNamed,
    /// The bytes are not those of the picture the story names.
    #[error("the picture sent is not the one the story names: its bytes, width or height differ")]
    Mismatch,
    /// The bytes are no picture.
    #[error("what was sent is not a PNG picture")]
    NotAPicture,
}

impl RunPictureRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(self) -> &'static str {
        match self {
            Self::NotNamed => "picture_not_named",
            Self::Mismatch => "picture_mismatch",
            Self::NotAPicture => "not_a_picture",
        }
    }
}
