//! The pictures of what a change shows, taken before the work and after it: how a command of the
//! person's own takes one, where its file lies, and what is known of it later.

mod files;
mod photographer;
mod pictures;

pub use files::ViewFiles;
pub(crate) use photographer::{Photographed, Photographer, WantedPicture};
pub(crate) use pictures::NoPicture;
pub use pictures::Pictures;

/// When a picture is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Before the first work, on the commit it starts from.
    Before,
    /// After the work, on the commit that passed the required checks.
    After,
}

impl Side {
    /// The word for it in the names of files and for a command.
    const fn word(self) -> &'static str {
        match self {
            Self::Before => "before",
            Self::After => "after",
        }
    }
}
