//! What a view is found by.

use std::fmt;

use yw_code_model::digest::Digest;
use yw_code_model::snapshot::{Revision, Shelf};

/// One view of the code of one repository. Two views never replace each other, and nothing of one shelf
/// is found from another.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ViewKey {
    /// Whose code it is.
    pub shelf: Shelf,
    /// Which of its views.
    pub name: ViewName,
}

/// Which view of a repository.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ViewName {
    /// The files of the working tree.
    Working,
    /// The files of the staging area.
    Staged,
    /// The files of a commit.
    Revision(Revision),
    /// The files of a commit as somebody else published them.
    Base(Revision),
    /// A published snapshot.
    Snapshot(Digest),
}

/// The text by which the view is kept.
impl fmt::Display for ViewName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Working => f.write_str("working"),
            Self::Staged => f.write_str("staged"),
            Self::Revision(revision) => write!(f, "revision:{revision}"),
            Self::Base(revision) => write!(f, "base:{revision}"),
            Self::Snapshot(digest) => write!(f, "snapshot:{digest}"),
        }
    }
}
