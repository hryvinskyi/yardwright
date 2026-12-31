//! The documents of a project: notes in Markdown and the files that lie beside them.

mod directory;
mod path;
mod role;

pub use directory::{Directory, Leads, LinkForm, PathTaken, Place, Retold, Standing, Target};
pub use path::{DocumentKind, DocumentPath, DocumentPathError, NameKey, PathKey};
pub use role::{DocumentRole, RoleRule, RoleRuleError, RoleSign};
