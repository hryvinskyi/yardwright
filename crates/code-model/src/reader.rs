//! The port through which a graph is read, and what limits a question to it.

mod resolution;
mod rows;

pub use resolution::{
    ModuleDigest, OutsideTarget, Resolution, ResolvedTarget, SymbolAddressDigest, Used,
};
pub use rows::{
    Binding, BindingSource, BindingTarget, Coverage, CoverageLevel, DeclarationRow, FileId,
    FileRow, ImportRow, LanguageCoverage, Moved, Observation, Page, ReferenceId, ReferenceRow,
    SourceFile, SymbolId,
};

use std::collections::BTreeMap;
use std::sync::Arc;

use thiserror::Error;

use crate::adapter::AdapterProgram;
use crate::facts::{FileFacts, FileModule, Import, Local, Skeleton};
use crate::gaps::{Gap, StopReason};
use crate::interfaces::InterfaceFact;
use crate::names::{Directory, Language, RelativePath};
use crate::packages::Package;
use crate::snapshot::Version;

/// Why a graph could not be read.
#[derive(Debug, Error)]
pub enum ReadError {
    /// What keeps the graph is busy or does not answer.
    #[error("the graph cannot be read now")]
    Unavailable(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// What is kept cannot be understood.
    #[error("the kept graph is damaged and has to be built anew")]
    Damaged(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// The snapshot was deleted while it was read.
    #[error("the snapshot is no longer kept")]
    Gone,
}

/// The programs outside that give facts, by the language that each of them reads.
pub type Programs = BTreeMap<Language, AdapterProgram>;

/// The part of a graph whose gaps are asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GapScope {
    /// All of it, with the gaps that are of no file.
    Everything,
    /// What was said of the files when they were chosen and of no single fact in them, with the gaps
    /// that are of no file.
    Listed,
    /// The files below a directory.
    Directory(Directory),
    /// One file.
    File(RelativePath),
    /// The extent of one declaration.
    Declaration(SymbolId),
}

/// One whole snapshot of a graph. Whatever is written meanwhile, a reader answers from the snapshot
/// it was opened on.
///
/// The methods are synchronous: a caller that must not wait calls them from a thread that may.
///
/// Rows come in the order of their ids, unless a method says otherwise, and an `after` gives the
/// rows behind that id. No method leaves out rows without saying so: one that takes `most` either
/// returns a [`Page`], which says whether there are more, or is asked for a sample.
pub trait GraphReader {
    /// Which code the snapshot is of.
    fn version(&self) -> &Version;

    /// The programs outside that gave the facts of the files of a language. A language that a grammar
    /// of this program's own reads has none.
    fn programs(&self) -> Result<Arc<Programs>, ReadError>;

    /// How well the files are covered.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn coverage(&self) -> Result<Coverage, ReadError>;

    /// The packages of the repository.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn packages(&self) -> Result<Arc<[Package]>, ReadError>;

    /// What documents say the repository offers or uses over the wire.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn interfaces(&self) -> Result<Arc<[InterfaceFact]>, ReadError>;

    /// One file; none when the snapshot does not hold it.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn file(&self, path: &RelativePath) -> Result<Option<FileRow>, ReadError>;

    /// Everything that a file says by itself; none when the snapshot does not hold it.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn facts(&self, file: FileId) -> Result<Option<Arc<FileFacts>>, ReadError>;

    /// What stands where in a file, for a question that needs no more of it; none when the snapshot
    /// does not hold it.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn skeleton(&self, file: FileId) -> Result<Option<Arc<Skeleton>>, ReadError>;

    /// The files in the order of their paths, from behind `after`.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn files(&self, after: Option<&RelativePath>, most: usize) -> Result<Page<FileRow>, ReadError>;

    /// The files that are exactly this module, in the order of their paths.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn files_of(&self, module: &FileModule) -> Result<Vec<FileRow>, ReadError>;

    /// The declarations of this name.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn declarations_named(
        &self,
        name: &str,
        most: usize,
    ) -> Result<Page<DeclarationRow>, ReadError>;

    /// The declarations whose name starts so, upper and lower case told apart.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn declarations_starting(
        &self,
        prefix: &str,
        most: usize,
    ) -> Result<Page<DeclarationRow>, ReadError>;

    /// One declaration; none when the snapshot does not hold it.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn declaration(&self, id: SymbolId) -> Result<Option<DeclarationRow>, ReadError>;

    /// The declaration whose name stands at this offset.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn declaration_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Option<DeclarationRow>, ReadError>;

    /// The declarations that this one holds directly.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn members(&self, container: SymbolId) -> Result<Vec<DeclarationRow>, ReadError>;

    /// The implementations whose type or whose contract may be a declaration of this name.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn implementations_of(&self, type_or_contract: &str) -> Result<Vec<DeclarationRow>, ReadError>;

    /// The declarations that name a supertype which may be a declaration of this name.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn subtypes_of(&self, name: &str) -> Result<Vec<DeclarationRow>, ReadError>;

    /// The imports of a file.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn imports(&self, file: FileId) -> Result<Arc<[Import]>, ReadError>;

    /// The imports of all files that begin with this segment, in the order of the files and of the
    /// places in them. What an import begins with is told by
    /// [`NamePath::beginnings`](crate::facts::NamePath::beginnings).
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn imports_from(&self, first: &str, most: usize) -> Result<Page<ImportRow>, ReadError>;

    /// One reference; none when the snapshot does not hold it.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn reference(&self, id: ReferenceId) -> Result<Option<ReferenceRow>, ReadError>;

    /// The references that are written with this name.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn references_named(
        &self,
        name: &str,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<ReferenceRow>, ReadError>;

    /// The references that stand in this declaration and in none that it holds.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn references_from(
        &self,
        source: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<ReferenceRow>, ReadError>;

    /// The reference whose name stands at this offset.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn reference_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Option<ReferenceRow>, ReadError>;

    /// The local variable or parameter that stands at this offset.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn local_at(&self, path: &RelativePath, offset: u32) -> Result<Option<Local>, ReadError>;

    /// The imports that may lead to a declaration of this name and give it another one.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn aliases_of(&self, name: &str) -> Result<Vec<ImportRow>, ReadError>;

    /// The targets that builds and programs outside name for a reference, those outside the
    /// repository too.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn bindings_from(&self, reference: ReferenceId) -> Result<Vec<Binding>, ReadError>;

    /// Whether the bindings of a reference are of another state of the code, from which something
    /// changed that may lead it elsewhere; none when they hold as they are given.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn moved(&self, reference: ReferenceId) -> Result<Option<Moved>, ReadError>;

    /// The references for which builds and programs outside name this target, in the order of the
    /// references. All bindings of one reference stand on one page.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn bindings_to(
        &self,
        target: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<Binding>, ReadError>;

    /// At most `most` of the gaps in a part of the graph, each with the file it is of.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn gaps(&self, scope: GapScope, most: usize) -> Result<Vec<Gap>, ReadError>;

    /// The files that hold this identifier where no reference covers it, in the order of their
    /// paths.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn mentions(&self, name: &str, most: usize) -> Result<Page<RelativePath>, ReadError>;

    /// The files that [`GraphReader::mentions`] cannot speak of, because the words of their texts are
    /// known only where the texts were read, in the order of their paths.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn wordless(&self) -> Result<Vec<RelativePath>, ReadError>;

    /// The declarations whose names hold some of the words, the best match first, each with its
    /// weight. A greater weight is a better match; weights of two readers do not compare. A word
    /// without its ending finds every word that begins with the four letters or more that are left, and
    /// a shorter one is found only whole, as [`sought`](crate::names::sought) tells. Nothing in a word
    /// is read as a query.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn search(
        &self,
        words: &[String],
        most: usize,
    ) -> Result<Vec<(DeclarationRow, f64)>, ReadError>;

    /// At most `most` of the runs that reports saw of a declaration.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn observations(&self, target: SymbolId, most: usize) -> Result<Vec<Observation>, ReadError>;

    /// What was kept of an earlier resolution of the reference, if it still holds.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn resolved(&self, reference: ReferenceId) -> Result<Option<Resolution>, ReadError>;

    /// Offers a resolution to be kept. It may be dropped without a word, so nothing may rest on it.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    fn keep(&self, resolution: &Resolution) -> Result<(), ReadError>;
}

/// What says that a question has taken enough.
pub trait Budget {
    /// The limit that is reached; none while the work may go on.
    fn stop(&self) -> Option<StopReason>;
}
