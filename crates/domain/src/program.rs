//! The names the program goes by, and which of a location's two names is in use.
//!
//! The program is `yw`, and it still answers to its older name `dibs`: a command line, a file or a
//! directory may carry either. Where a file or a directory has a name of each kind, the one in use
//! is the new one when it exists, otherwise the older one when it exists, otherwise the new one,
//! which is the only name the program ever creates. An older file or directory is never moved,
//! renamed or deleted.

mod version;

pub use version::{ProgramVersion, ProgramVersionError};

/// The program's name.
pub const NAME: &str = "yw";

/// The program's older name, which it still answers to.
pub const OLDER_NAME: &str = "dibs";

/// Every name the program goes by, its own first.
pub const NAMES: [&str; 2] = [NAME, OLDER_NAME];

/// Whether `name` is one the program goes by.
pub fn is_name(name: &str) -> bool {
    NAMES.contains(&name)
}

/// What a member whose handle is one of the program's names is shown with after the handle.
/// Nothing the program writes carries it.
const MEMBER_MARK: &str = " (member)";

/// Who wrote something, as every text a person or an agent reads names them.
///
/// Its display is the one word for the sender: the program is shown by its name; a member by
/// their handle, except that a member whose handle is one of the program's names, which
/// enrolment refuses to new members but a member enrolled earlier may still hold, is shown with
/// ` (member)` after the handle (`yw (member)`), so a member's words never read as the
/// program's. What is stored and sent over the wire for the program stays its older name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sender<'a> {
    /// The program, writing in a project's name.
    Program,
    /// A member, by handle.
    Member(&'a str),
}

impl std::fmt::Display for Sender<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Program => f.write_str(NAME),
            Self::Member(handle) if is_name(handle) => write!(f, "{handle}{MEMBER_MARK}"),
            Self::Member(handle) => f.write_str(handle),
        }
    }
}

/// The name the program answers to when it is started from a file whose name without its
/// extension is `stem`: that name when it is one of the program's, compared without regard to
/// case as Windows compares file names, and the program's own name otherwise.
pub fn started_as(stem: &str) -> &'static str {
    NAMES
        .into_iter()
        .find(|name| name.eq_ignore_ascii_case(stem))
        .unwrap_or(NAME)
}

/// The program's other name beside the one a file named `stem` carries: the older name beside
/// its own and its own beside the older; none for a file of any other name.
pub fn other_name(stem: &str) -> Option<&'static str> {
    if NAME.eq_ignore_ascii_case(stem) {
        Some(OLDER_NAME)
    } else if OLDER_NAME.eq_ignore_ascii_case(stem) {
        Some(NAME)
    } else {
        None
    }
}

/// Which of a location's two names is in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InUse {
    /// The location under the new name, which exists.
    New,
    /// The location under the older name, which exists while the new one does not.
    Old,
    /// Neither exists: the location is the new one, to be created when something is written.
    NewToCreate,
}

impl InUse {
    /// The name in use, from whether the location exists under each name.
    pub fn of(new_exists: bool, old_exists: bool) -> Self {
        if new_exists {
            Self::New
        } else if old_exists {
            Self::Old
        } else {
            Self::NewToCreate
        }
    }

    /// The location in use of the two: the older one only when it alone exists.
    pub fn pick<T>(self, new: T, old: T) -> T {
        match self {
            Self::Old => old,
            Self::New | Self::NewToCreate => new,
        }
    }

    /// The location in use of the two, when one of them exists.
    pub fn existing<T>(self, new: T, old: T) -> Option<T> {
        match self {
            Self::New => Some(new),
            Self::Old => Some(old),
            Self::NewToCreate => None,
        }
    }
}

#[cfg(test)]
mod tests;
