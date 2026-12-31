//! What a file declares.

use serde::{Deserialize, Serialize};

use super::{Condition, LocalId, NamePath};
use crate::digest::Digest;
use crate::place::{Site, Span};
use crate::terms::Term;

/// What a declaration declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeclarationKind {
    /// A function that no type holds, or a macro.
    Function,
    /// A function that a type, an interface or an implementation holds.
    Method,
    /// A field or a property.
    Field,
    /// A constant or a static value.
    Constant,
    /// A class or a structure.
    Type,
    /// An interface.
    Interface,
    /// A trait.
    Trait,
    /// An enumeration.
    Enum,
    /// One of the values of an enumeration.
    Variant,
    /// Another name of a type.
    Alias,
    /// A module inside the file.
    Module,
    /// A block that gives a type its members, with or without an interface it fulfils.
    Implementation,
    /// A kind this version does not know.
    #[serde(other)]
    Other,
}

impl DeclarationKind {
    /// The kind as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::Method => "method",
            Self::Field => "field",
            Self::Constant => "constant",
            Self::Type => "type",
            Self::Interface => "interface",
            Self::Trait => "trait",
            Self::Enum => "enum",
            Self::Variant => "variant",
            Self::Alias => "type alias",
            Self::Module => "module",
            Self::Implementation => "implementation",
            Self::Other => "definition",
        }
    }

    /// Whether what stands in it runs only when it is called.
    pub const fn is_function(self) -> bool {
        match self {
            Self::Function | Self::Method => true,
            Self::Field
            | Self::Constant
            | Self::Type
            | Self::Interface
            | Self::Trait
            | Self::Enum
            | Self::Variant
            | Self::Alias
            | Self::Module
            | Self::Implementation
            | Self::Other => false,
        }
    }
}

/// Who may name a declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    /// Everybody.
    Public,
    /// Its own package, or a part of it, or what extends it.
    Package,
    /// What stands beside it.
    Private,
}

/// How a declaration takes over the members of another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupertypeRole {
    /// It extends it.
    Extends,
    /// It promises its members.
    Implements,
    /// It takes the members in as its own.
    Mixes,
}

/// A type that a declaration names as one it stands under.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Supertype {
    /// How it takes its members over.
    pub role: SupertypeRole,
    /// The type.
    pub path: NamePath,
    /// Where it names it.
    pub site: Site,
}

/// A parameter of a function.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Parameter {
    /// Its name.
    pub name: String,
    /// Its type.
    pub term: Term,
}

/// A macro that stands at a declaration as an attribute and may give its type more than the text has.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Attribute {
    /// Its path as the text has it.
    pub name: String,
    /// Whether it does no more than fulfil the contract of its own name.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub only_fulfils: bool,
}

/// One thing that a file declares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Declaration {
    /// Its id, which is its position among the declarations of the file.
    pub id: LocalId,
    /// The declaration that holds it: a type, an implementation, a function it is written in. A
    /// module inside the file is no container; `module` names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<LocalId>,
    /// The modules inside the file that it stands in, the outermost first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub module: Vec<String>,
    /// Its name; for an implementation, that of the type.
    pub name: String,
    /// The names of its own type parameters, in their order. Those of what holds it are not
    /// repeated.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub generics: Vec<String>,
    /// What it is.
    pub kind: DeclarationKind,
    /// Who may name it.
    pub visibility: Visibility,
    /// Whether it is there for tests only.
    #[serde(default)]
    pub test: bool,
    /// Whether what extends its type, or what fulfils the contract that holds it, may put another
    /// one in its place.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub replaceable: bool,
    /// Whether its own file may bind its name to something else while the program runs: the file
    /// gives the name another value, or what stands on the declaration may put another one there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rebound: bool,
    /// Whether only the type itself has it and no value of the type, where a language keeps the
    /// members of the two apart in one type, as `static` does in JavaScript.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_type: bool,
    /// The conditions of compilation it stands under: its own, and those of what holds it in the
    /// file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    /// Where its name stands.
    pub site: Site,
    /// All of it, with its body.
    pub extent: Span,
    /// The digest of what those who use it depend on, an inferred result among it. For a macro it
    /// is of the whole text. Neither its own name nor the formatting nor a comment changes it.
    pub signature: Digest,
    /// The digest of the rest, by the same rule.
    pub body: Digest,
    /// How many tokens the body has.
    pub tokens: u32,
    /// The type that using it gives: the result of a function, the type of a field or a constant. Of
    /// an implementation it is the type whose members it holds, with the arguments that the text
    /// gives it. Of a type or a module it says nothing.
    pub result: Term,
    /// The parameters of a function.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<Parameter>,
    /// The types it names as those it stands under.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supertypes: Vec<Supertype>,
    /// Of an implementation, the type whose members it holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<NamePath>,
    /// Of an implementation, the interface or the trait it fulfils.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract: Option<NamePath>,
    /// The macros at it that may give its type more members than the text has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<Attribute>,
}

const fn yes() -> bool {
    true
}

/// Serde hands the field over by reference.
fn is_yes(own: &bool) -> bool {
    *own
}
