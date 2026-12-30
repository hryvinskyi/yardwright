//! The operations that a repository offers or uses over the wire, as its documents describe them.

mod asyncapi;
mod contents;
mod document;
mod json;
mod openapi;
mod report;
mod tree;
mod yaml;

pub(crate) use asyncapi::AsyncApiReader;
pub(crate) use openapi::OpenApiReader;

use yw_code_model::gaps::Gap;
use yw_code_model::interfaces::InterfaceFact;
use yw_code_model::names::RelativePath;

/// The formats that a document may be written in, by the ending of its name.
const ENDINGS: [&str; 3] = ["json", "yaml", "yml"];

/// Reads the documents of one kind that describe interfaces.
pub trait InterfaceReader: Send + Sync {
    /// Whether a file of this name is one of its documents.
    fn reads(&self, file_name: &str) -> bool;

    /// Its name with the version of its rules. What it makes of a text is the same for as long as this
    /// is.
    fn version(&self) -> &'static str;

    /// The operations that a document describes. What cannot be read of it is a gap.
    fn operations(&self, path: &RelativePath, text: &[u8]) -> InterfaceReport;
}

/// What a document says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InterfaceReport {
    /// The operations.
    pub operations: Vec<Described>,
    /// What could not be read, each with the document it is in.
    pub gaps: Vec<Gap>,
    /// Whether the document may describe operations that are not among these. Not every gap means
    /// that: where a part of an operation is not known, the operation is.
    pub has_more: bool,
}

/// An operation as a document describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    /// The name that tells the operation from the others of the document. The code that serves or
    /// uses it often has the same one.
    pub name: Option<String>,
    /// What the document says of it. No handler is named, and an operation of HTTP has no side:
    /// both rest on the code.
    pub fact: InterfaceFact,
}

/// Whether a file is a document of a kind: it is called by the word of the kind, alone or behind a
/// name of its own as in `shop.openapi.yaml`.
fn is_called(file_name: &str, word: &str) -> bool {
    let name = file_name.to_ascii_lowercase();
    let Some((stem, ending)) = name.rsplit_once('.') else {
        return false;
    };
    let own = stem.strip_suffix(word);
    ENDINGS.contains(&ending) && own.is_some_and(|own| own.is_empty() || own.ends_with('.'))
}
