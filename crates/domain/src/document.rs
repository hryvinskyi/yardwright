//! The documents of a project: notes in Markdown and the files that lie beside them.

mod conflict;
mod directory;
mod kept;
mod link_fault;
mod path;
mod role;
mod version;
mod writing;

pub use conflict::{ConflictEnd, ConflictState, DocumentConflict, Editions};
pub use directory::{Directory, Leads, LinkForm, PathTaken, Place, Retold, Standing, Target};
pub use kept::{Document, FormerPath};
pub use link_fault::{FaultyLink, LinkAt, LinkFault};
pub use path::{DocumentKind, DocumentPath, DocumentPathError, NameKey, PathKey};
pub use role::{DocumentRole, RoleRule, RoleRuleError, RoleSign, SupersededSign};
pub use version::{
    ContentDigest, ContentDigestError, DocumentAuthor, DocumentVersion, VersionCause,
};
pub use writing::{loses_much, straightened};
