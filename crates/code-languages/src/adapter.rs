//! What reads the source files of one language.

use thiserror::Error;
use yw_code_model::facts::{FactsError, FileFacts, GrammarVersion};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::TextTooLong;
use yw_code_model::reader::Budget;

/// What the facts of a language can state. What they cannot state is not known, which is another
/// thing than not there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Capabilities {
    /// Which names are called, and of what.
    pub calls: bool,
    /// The types of values, of results and of members.
    pub types: bool,
    /// What a check leaves of the type of a variable.
    pub narrowing: bool,
    /// The conditions of compilation.
    pub conditions: bool,
}

/// Why a file has no facts, not even the one that it could not be read.
#[derive(Debug, Error)]
pub enum ExtractError {
    /// The grammar was built for another version of the parser.
    #[error("the parser does not take the grammar of the language")]
    Grammar(#[from] tree_sitter::LanguageError),
    /// The text is longer than an offset can say.
    #[error(transparent)]
    TooLong(#[from] TextTooLong),
    /// What was gathered does not hold together, as when a directory has a name that no fact can
    /// hold.
    #[error("the facts of the file do not hold together: {0}")]
    Broken(#[from] FactsError),
    /// A program outside that reads the language gave out, whatever file it is asked for.
    #[error("the program that reads the language gave out: {0}")]
    Program(String),
}

/// Reads the source files of one language.
pub trait LanguageAdapter: Send + Sync {
    /// The language.
    fn language(&self) -> Language;

    /// The version of the grammar and of the adapter's own rules. The same text gives the same facts
    /// as long as it stays the same.
    fn grammar(&self) -> GrammarVersion;

    /// Whether the name of the file says that it is in this language.
    fn reads(&self, path: &RelativePath) -> bool;

    /// What the facts can state.
    fn capabilities(&self) -> Capabilities;

    /// The facts of a file. What could not be read is a gap among them. When the budget ends before
    /// the file was read whole, that gap is all there is, so that a slow machine never gives other
    /// facts than a fast one.
    ///
    /// # Errors
    /// [`ExtractError`] when there cannot be facts of the file at all.
    fn extract(
        &self,
        path: &RelativePath,
        text: &[u8],
        budget: &dyn Budget,
    ) -> Result<FileFacts, ExtractError>;
}
