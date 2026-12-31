//! What a file names: references, imports, local variables and modules in other files.

use serde::{Deserialize, Serialize};

use super::{Condition, LocalId, ModuleRef, NamePath};
use crate::place::Site;
use crate::terms::Term;

/// What a name is used for at one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceRole {
    /// It is called.
    Call,
    /// It is read as a value.
    Value,
    /// It names a type.
    Type,
    /// It is read or written as a field.
    Field,
    /// It is imported.
    Import,
    /// It is named as a type that something stands under.
    Supertype,
    /// It is expanded as a macro.
    Macro,
}

/// Where a reference leads, as far as its file can tell.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// A name that is looked for in modules.
    Path(NamePath),
    /// A member of a value or of a type.
    Member {
        /// The type the member is taken of.
        receiver: Term,
        /// The member's name.
        name: String,
    },
    /// A name that is known only while the program runs.
    Dynamic,
}

/// One place where the file uses a name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reference {
    /// Its id, which is its position among the references of the file.
    pub id: LocalId,
    /// The innermost declaration it stands in; none at the top of the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<LocalId>,
    /// The name as it stands there, which may be an alias.
    pub name: String,
    /// What it is used for.
    pub role: ReferenceRole,
    /// Where it leads.
    pub target: Target,
    /// The conditions of compilation it stands under.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    /// Where the name stands.
    pub site: Site,
}

/// One name, or everything of a module, that the file takes in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Import {
    /// The name it has in the file; none when the import gives no name of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether others can take it from this file in turn.
    #[serde(default)]
    pub exported: bool,
    /// What is imported.
    pub path: NamePath,
    /// Whether it takes in everything of the module.
    #[serde(default)]
    pub everything: bool,
    /// The conditions of compilation it stands under.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    /// Where it stands.
    pub site: Site,
}

/// A local variable or a parameter at one place that binds or reads it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Local {
    /// Its name.
    pub name: String,
    /// The place.
    pub site: Site,
    /// Its type at that place: narrowed inside a branch, joined after it.
    pub term: Term,
}

/// A module that the file declares and another file holds.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ChildModule {
    /// The module.
    pub module: ModuleRef,
    /// The conditions of compilation under which it is part of the program. They stand on
    /// everything in its file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
}
