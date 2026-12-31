//! Where the files of a view and the facts of a file come from.

use std::collections::BTreeMap;
use std::error::Error;

use thiserror::Error;
use yw_code_model::facts::{FactsVersion, FileFacts, GrammarVersion};
use yw_code_model::gaps::Gap;
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::packages::Package;
use yw_code_model::snapshot::{Layer, Revision, SelectionVersion};

/// The files that a view is to hold. Several of them are read at one time.
pub trait ViewSource: Sync {
    /// Lists the files with what else is known of the view, without reading their texts.
    ///
    /// # Errors
    /// [`SourceError`] when the files cannot be listed.
    fn list(&self) -> Result<Listing, SourceError>;

    /// The bytes of a listed file.
    ///
    /// # Errors
    /// [`SourceError::Moved`] when the file is no longer what was listed.
    fn read(&self, file: &ListedFile) -> Result<Vec<u8>, SourceError>;

    /// Whether listing the files again would give the same.
    ///
    /// # Errors
    /// [`SourceError`] when that cannot be told.
    fn is_still(&self, listing: &Listing) -> Result<bool, SourceError>;
}

/// Why the files of a view could not be had.
#[derive(Debug, Error)]
pub enum SourceError {
    /// They changed since they were listed.
    #[error("the files changed while they were read")]
    Moved,
    /// They cannot be read.
    #[error("the files cannot be read")]
    Unreadable(#[source] Box<dyn Error + Send + Sync>),
}

/// The files of a view and what holds for all of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    /// The revision. Under a staged or a working layer it is the one the changes lie on.
    pub revision: Revision,
    /// Which files over that revision.
    pub layer: Layer,
    /// When the files were listed, in RFC 3339.
    pub at: Option<String>,
    /// The rules by which the files were chosen.
    pub selection: SelectionVersion,
    /// The files that are to be read, each path once.
    pub files: Vec<ListedFile>,
    /// The packages of the repository.
    pub packages: Vec<Package>,
    /// What is not known and stands in the facts of no file, such as why a file is not to be read.
    pub gaps: Vec<Gap>,
    /// How many files are not to be read, because nothing knows their language or a limit leaves them
    /// out.
    pub unread: u64,
}

/// A file that is to be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedFile {
    /// Its path.
    pub path: RelativePath,
    /// A text that is another one whenever the file may have changed.
    pub stamp: String,
    /// The language to read it as.
    pub language: Language,
}

/// What turns the bytes of a file into its facts. It does so for several files at one time.
pub trait Extractor: Sync {
    /// By which rules it does so.
    fn versions(&self) -> Versions;

    /// The facts of a file. The same bytes at the same path give the same facts for as long as the
    /// versions stay.
    ///
    /// # Errors
    /// What kept it from giving facts. A text that cannot be parsed is no such thing: its facts have a
    /// gap. A panic counts as an error of the file.
    fn extract(
        &self,
        path: &RelativePath,
        language: &Language,
        bytes: &[u8],
    ) -> Result<FileFacts, ExtractError>;
}

/// What kept an extractor from giving the facts of a file.
pub type ExtractError = Box<dyn Error + Send + Sync>;

/// The rules by which facts are made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Versions {
    /// Those of all languages.
    pub facts: FactsVersion,
    /// The grammar of each language that can be read.
    pub grammars: BTreeMap<Language, GrammarVersion>,
}
