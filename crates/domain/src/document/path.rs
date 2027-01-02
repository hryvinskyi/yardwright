//! Where a document lies in its project, and which two names are one.

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use unicode_normalization::UnicodeNormalization;

use crate::text::{hides_or_breaks, string_value};

/// Signs that Windows takes for its own, and those that end or part the name inside `[[…]]`.
const REFUSED_SIGNS: &str = "\\:*?\"<>|#^[]";

/// The names Windows keeps for devices, whatever stands behind a dot.
const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];

/// The path of a document in its project: folders and a name joined by `/`, never absolute.
///
/// A folder on any system can hold it, and a link can name it. Its letters are composed (NFC).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DocumentPath(String);

/// Why a text is no path of a document. The part is the folder or the name that is at fault.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DocumentPathError {
    /// It has no part, or an empty one: `a//b`, a `/` at the start or at the end.
    #[error("a path has a folder or a name that is empty")]
    Empty,
    /// It is longer than [`DocumentPath::LONGEST`].
    #[error("a path is longer than {} bytes", DocumentPath::LONGEST)]
    TooLong,
    /// A part is longer than [`DocumentPath::LONGEST_PART`].
    #[error("\"{0}\" is longer than {most} bytes", most = DocumentPath::LONGEST_PART)]
    PartTooLong(String),
    /// A part begins with a dot: `.`, `..` or a hidden file.
    #[error("\"{0}\" begins with a dot")]
    Dot(String),
    /// A part begins or ends with a space, or ends with a dot, which Windows drops.
    #[error("\"{0}\" begins or ends with a space, or ends with a dot")]
    Edge(String),
    /// A part has a sign that some system or a link takes for its own.
    #[error("\"{part}\" has the sign {sign:?}, which a file or a link cannot have in its name")]
    Sign {
        /// The part.
        part: String,
        /// The sign.
        sign: char,
    },
    /// Windows keeps the name for a device.
    #[error("\"{0}\" is the name of a device on Windows")]
    Device(String),
}

/// What a document is, by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocumentKind {
    /// Markdown.
    Note,
    /// Anything else: a picture, code, a drawing.
    File,
}

/// A path as it is compared with another: two paths that one folder of some system cannot hold side by side
/// have the same one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PathKey(String);

/// The name of a document as `[[…]]` looks for it, without folders; a note has it without `.md`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NameKey(String);

impl DocumentPath {
    /// The longest path, in bytes.
    pub const LONGEST: usize = 1024;
    /// The longest folder or name, in bytes.
    pub const LONGEST_PART: usize = 255;

    /// Parses a path and composes its letters.
    ///
    /// # Errors
    /// [`DocumentPathError`] for the first rule it breaks.
    pub fn parse(text: &str) -> Result<Self, DocumentPathError> {
        let path: String = text.nfc().collect();
        if path.len() > Self::LONGEST {
            return Err(DocumentPathError::TooLong);
        }
        for part in path.split('/') {
            judge(part)?;
        }
        Ok(Self(path))
    }

    /// The folder it lies in; `None` at the top of the project.
    pub fn folder(&self) -> Option<&str> {
        self.0.rsplit_once('/').map(|(folder, _)| folder)
    }

    /// Its name, with what stands behind the last dot.
    pub fn name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }

    /// Its name as a link writes it: without `.md` for a note.
    pub fn title(&self) -> &str {
        note_title(self.name()).unwrap_or(self.name())
    }

    /// What it is.
    pub fn kind(&self) -> DocumentKind {
        match note_title(self.name()) {
            Some(_) => DocumentKind::Note,
            None => DocumentKind::File,
        }
    }

    /// The path as it is compared.
    pub fn key(&self) -> PathKey {
        PathKey(compared(&self.0))
    }

    /// The name as a link looks for it.
    pub fn name_key(&self) -> NameKey {
        NameKey(compared(self.title()))
    }
}

string_value!(DocumentPath, DocumentPathError);

impl PathKey {
    /// The text to keep and to look for.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl NameKey {
    /// The names that a link can mean whose path ends with `part`: as it is written, and without what says
    /// that it is a note.
    pub(super) fn meant_by(part: &str) -> impl Iterator<Item = Self> {
        let names = [Some(part), note_title(part)].into_iter().flatten();
        names.map(|name| Self(compared(name)))
    }

    /// The text to keep and to look for.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn judge(part: &str) -> Result<(), DocumentPathError> {
    // A name of signs that nobody sees is as good as none.
    if compared(part).is_empty() {
        return Err(DocumentPathError::Empty);
    }
    if part.len() > DocumentPath::LONGEST_PART {
        return Err(DocumentPathError::PartTooLong(part.to_owned()));
    }
    if part.starts_with('.') {
        return Err(DocumentPathError::Dot(part.to_owned()));
    }
    let is_refused = |sign: &char| {
        sign.is_control()
            || REFUSED_SIGNS.contains(*sign)
            || (hides_or_breaks(*sign) && !joins(*sign))
    };
    if let Some(sign) = part.chars().find(is_refused) {
        let part = part.to_owned();
        return Err(DocumentPathError::Sign { part, sign });
    }
    if part.trim() != part || part.ends_with('.') {
        return Err(DocumentPathError::Edge(part.to_owned()));
    }
    if is_device(part) {
        return Err(DocumentPathError::Device(part.to_owned()));
    }
    Ok(())
}

/// Signs that nobody sees and that words of some languages and emoji are written with.
const fn joins(sign: char) -> bool {
    matches!(sign, '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}')
}

fn is_device(part: &str) -> bool {
    let name = part.split('.').next().unwrap_or(part).trim_end();
    let name = name.to_ascii_lowercase();
    let is_port = |name: &str| {
        let number = name
            .strip_prefix("com")
            .or_else(|| name.strip_prefix("lpt"));
        number.is_some_and(|number| {
            let mut signs = number.chars();
            let is_one = matches!(signs.next(), Some('1'..='9' | '¹' | '²' | '³'));
            is_one && signs.next().is_none()
        })
    };
    DEVICES.contains(&name.as_str()) || is_port(&name)
}

/// `text` without the difference between capital and small letters, between a letter with its mark and the one
/// sign for both, and without the signs that nobody sees.
pub(super) fn compared(text: &str) -> String {
    text.chars()
        .filter(|sign| !joins(*sign))
        // Through the capital one: a letter that has two small forms has one key.
        .flat_map(char::to_uppercase)
        .flat_map(char::to_lowercase)
        .nfc()
        .collect()
}

/// The name of a note without what says that it is one.
fn note_title(name: &str) -> Option<&str> {
    let (title, behind) = name.rsplit_once('.')?;
    behind.eq_ignore_ascii_case("md").then_some(title)
}

impl fmt::Display for DocumentKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Note => "note",
            Self::File => "file",
        })
    }
}

#[cfg(test)]
#[path = "path_tests.rs"]
mod tests;
