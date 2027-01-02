//! What somebody wrote to name a place in the code.

use serde::{Deserialize, Serialize};

/// A place as it was written. It need not be anywhere.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Address {
    /// A file or a directory: its path, or the end of it, with the ending of the file or without.
    File {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lines: Option<Lines>,
    },
    /// A symbol of a file, by its names from the outer one to its own.
    InFile { path: String, symbol: Vec<String> },
    /// A symbol, by its names from the outer one to its own.
    Symbol(Vec<String>),
}

/// Lines of a file, both ends included, the first line being 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Lines {
    pub first: u32,
    pub last: u32,
}
