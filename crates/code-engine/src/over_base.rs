//! Local files over the revision that builds spoke of.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::digest::Digester;
use yw_code_model::facts::{FileFacts, FileModule, Import, Local, Skeleton};
use yw_code_model::gaps::Gap;
use yw_code_model::interfaces::InterfaceFact;
use yw_code_model::names::RelativePath;
use yw_code_model::packages::Package;
use yw_code_model::reader::{
    Binding, BindingTarget, Coverage, DeclarationRow, FileId, FileRow, GapScope, GraphReader,
    ImportRow, Moved, Observation, Page, Programs, ReadError, ReferenceId, ReferenceRow,
    Resolution, SourceFile, SymbolId,
};
use yw_code_model::snapshot::Version;

use crate::error::EngineError;
use crate::moved::Shift;
use crate::visible::pages::whole_references;

/// What differs between two states of the code and stands in neither of their graphs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unheld {
    /// Whether the text of a manifest is another.
    pub manifests: bool,
    /// The source files that were not read, because they are too large or may not be opened, and are
    /// not known to be the same.
    pub files: Vec<RelativePath>,
}

/// A graph of local files with what builds and reports said of the revision that they lie on.
///
/// Of a file that has the same text there, everything is given. Where something changed that may
/// lead a reference elsewhere, that is said with it, so that the word of a build is no proof.
pub struct OverBase<'a, R: ?Sized> {
    reader: &'a R,
    base: Option<Base<'a, R>>,
    version: Version,
}

/// The revision, and what was found out of it already.
struct Base<'a, R: ?Sized> {
    reader: &'a R,
    unheld: Unheld,
    shift: OnceCell<Shift>,
    words: RefCell<BTreeMap<ReferenceId, Arc<Words>>>,
    bound: RefCell<BTreeMap<SymbolId, Arc<[Binding]>>>,
    kept: RefCell<BTreeMap<ReferenceId, Resolution>>,
}

/// What builds said of a reference.
#[derive(Default)]
struct Words {
    bindings: Vec<Binding>,
    moved: Option<Moved>,
}

impl Words {
    const fn is_silent(&self) -> bool {
        self.bindings.is_empty() && self.moved.is_none()
    }
}

/// How many bindings to one definition are read at once.
const BINDINGS_AT_ONCE: usize = 1000;

impl<'a, R: GraphReader + ?Sized> OverBase<'a, R> {
    /// The local files over the revision.
    pub fn new(reader: &'a R, base: &'a R, unheld: Unheld) -> Self {
        let mut version = reader.version().clone();
        // An index that was taken in for the revision gives other answers to the same files.
        let mut digester = Digester::new();
        digester
            .part(version.snapshot.as_bytes())
            .part(base.version().snapshot.as_bytes());
        version.snapshot = digester.finish();
        Self {
            reader,
            base: Some(Base {
                reader: base,
                unheld,
                shift: OnceCell::new(),
                words: RefCell::default(),
                bound: RefCell::default(),
                kept: RefCell::default(),
            }),
            version,
        }
    }

    /// A graph over which nothing was said of another state.
    pub fn alone(reader: &'a R) -> Self {
        Self {
            reader,
            base: None,
            version: reader.version().clone(),
        }
    }

    /// Whether a file is the one that the revision has, and nothing changed that may lead a name in
    /// it elsewhere.
    ///
    /// # Errors
    /// [`ReadError`] when one of the graphs cannot be read.
    pub fn holds(&self, path: &RelativePath) -> Result<bool, ReadError> {
        let Some(base) = &self.base else {
            return Ok(false);
        };
        match base.same(self.reader, path)? {
            Some((_, now)) => base.leaves(self.reader, &now.file),
            None => Ok(false),
        }
    }

    /// What builds said of a reference in the revision; none when nothing was said there.
    fn words(&self, reference: ReferenceId) -> Result<Option<Arc<Words>>, ReadError> {
        let Some(base) = &self.base else {
            return Ok(None);
        };
        let words = base.words(self.reader, reference)?;
        Ok(Some(words).filter(|words| !words.is_silent()))
    }
}

impl<R: GraphReader + ?Sized> Base<'_, R> {
    /// A file in both states, the revision first; none when it is not the same in them. The ids of
    /// what such a file holds are the same as well.
    fn same(
        &self,
        reader: &R,
        path: &RelativePath,
    ) -> Result<Option<(FileRow, FileRow)>, ReadError> {
        let both = self.reader.file(path)?.zip(reader.file(path)?);
        Ok(both
            .filter(|(base, now)| base.file.content == now.file.content && base.facts == now.facts))
    }

    fn leaves(&self, reader: &R, file: &SourceFile) -> Result<bool, ReadError> {
        let shift = match self.shift.get() {
            Some(shift) => shift,
            None => {
                let shift = Shift::between(self.reader, reader, &self.unheld).map_err(unread)?;
                self.shift.get_or_init(|| shift)
            }
        };
        shift.leaves((self.reader, reader), file).map_err(unread)
    }

    /// A definition of the revision as the local files hold it; none when its file is another.
    fn now(&self, reader: &R, symbol: SymbolId) -> Result<Option<SymbolId>, ReadError> {
        let Some(row) = self.reader.declaration(symbol)? else {
            return Ok(None);
        };
        let same = self.same(reader, &row.file.path)?;
        Ok(same.map(|(_, now)| SymbolId {
            file: now.file.id,
            ..symbol
        }))
    }

    /// A definition of the local files as the revision holds it; none when its file is another.
    fn before(&self, reader: &R, symbol: SymbolId) -> Result<Option<SymbolId>, ReadError> {
        let Some(row) = reader.declaration(symbol)? else {
            return Ok(None);
        };
        let same = self.same(reader, &row.file.path)?;
        Ok(same.map(|(base, _)| SymbolId {
            file: base.file.id,
            ..symbol
        }))
    }

    fn words(&self, reader: &R, reference: ReferenceId) -> Result<Arc<Words>, ReadError> {
        if let Some(known) = self.words.borrow().get(&reference) {
            return Ok(Arc::clone(known));
        }
        let words = Arc::new(self.find_words(reader, reference)?);
        let mut known = self.words.borrow_mut();
        known.insert(reference, Arc::clone(&words));
        Ok(words)
    }

    fn find_words(&self, reader: &R, reference: ReferenceId) -> Result<Words, ReadError> {
        // What was said of the local files themselves stands before it.
        if !reader.bindings_from(reference)?.is_empty() {
            return Ok(Words::default());
        }
        let Some(row) = reader.reference(reference)? else {
            return Ok(Words::default());
        };
        let Some((base, now)) = self.same(reader, &row.file.path)? else {
            return self.lost_words(&row);
        };
        let told = self.reader.bindings_from(ReferenceId {
            file: base.file.id,
            ..reference
        })?;
        let Some(from) = told.first().map(|binding| binding.revision.clone()) else {
            return Ok(Words::default());
        };
        let mut bindings = Vec::new();
        let mut ends = false;
        for binding in told {
            let target = match binding.target {
                BindingTarget::Here(target) => self.now(reader, target)?.map(BindingTarget::Here),
                BindingTarget::Outside(target) => Some(BindingTarget::Outside(target)),
            };
            ends |= target.is_none();
            bindings.extend(target.map(|target| Binding {
                reference,
                target,
                ..binding
            }));
        }
        let holds = !ends && self.leaves(reader, &now.file)?;
        Ok(Words {
            bindings,
            moved: (!holds).then_some(Moved { from, ends }),
        })
    }

    /// Whether builds said something of a reference like this one before its file was changed. Which
    /// of several it was is not known any more, and so nothing of what they said is given.
    fn lost_words(&self, row: &ReferenceRow) -> Result<Words, ReadError> {
        let Some(base) = self.reader.file(&row.file.path)? else {
            return Ok(Words::default());
        };
        let Some(facts) = self.reader.facts(base.file.id)? else {
            return Ok(Words::default());
        };
        let of = &row.reference;
        let like_it = facts.references.iter();
        for one in like_it.filter(|one| one.name == of.name && one.role == of.role) {
            let told = self.reader.bindings_from(ReferenceId {
                file: base.file.id,
                local: one.id,
            })?;
            if let Some(binding) = told.into_iter().next() {
                return Ok(Words {
                    bindings: Vec::new(),
                    moved: Some(Moved {
                        from: binding.revision,
                        ends: true,
                    }),
                });
            }
        }
        Ok(Words::default())
    }

    /// Every binding to a definition, in the order of the references.
    fn bound(&self, reader: &R, target: SymbolId) -> Result<Arc<[Binding]>, ReadError> {
        if let Some(known) = self.bound.borrow().get(&target) {
            return Ok(Arc::clone(known));
        }
        let mut references = BTreeSet::new();
        if let Some(before) = self.before(reader, target)? {
            let mut after = None;
            loop {
                let page = self.reader.bindings_to(before, after, BINDINGS_AT_ONCE)?;
                after = page.rows.last().map(|binding| binding.reference);
                for binding in page.rows {
                    references.extend(self.reference_now(reader, binding.reference)?);
                }
                if !page.more || after.is_none() {
                    break;
                }
            }
        }
        let mut bound = Vec::new();
        for reference in references {
            let words = self.words(reader, reference)?;
            let to_it = words.bindings.iter();
            bound.extend(
                to_it
                    .filter(|binding| binding.target == BindingTarget::Here(target))
                    .cloned(),
            );
        }
        let bound: Arc<[Binding]> = bound.into();
        self.bound.borrow_mut().insert(target, Arc::clone(&bound));
        Ok(bound)
    }

    fn reference_now(
        &self,
        reader: &R,
        reference: ReferenceId,
    ) -> Result<Option<ReferenceId>, ReadError> {
        let Some(row) = self.reader.reference(reference)? else {
            return Ok(None);
        };
        let same = self.same(reader, &row.file.path)?;
        Ok(same.map(|(_, now)| ReferenceId {
            file: now.file.id,
            ..reference
        }))
    }
}

/// The error of a question that nothing ends but a graph that cannot be read.
fn unread(error: EngineError) -> ReadError {
    match error {
        EngineError::Read(error) => error,
        error @ (EngineError::Stopped(_)
        | EngineError::NoSuchRepository
        | EngineError::RepositoryTwice
        | EngineError::NoSuchReference
        | EngineError::NoSuchDeclaration
        | EngineError::NoSuchFile(_)
        | EngineError::NoSuchPlace { .. }
        | EngineError::QuestionTooLong { .. }
        | EngineError::TooManyNames { .. }
        | EngineError::EmptyQuestion
        | EngineError::OutOfBounds { .. }
        | EngineError::Continuation(_)
        | EngineError::Encode(_)) => ReadError::Damaged(Box::new(error)),
    }
}

impl<R: GraphReader + ?Sized> GraphReader for OverBase<'_, R> {
    fn version(&self) -> &Version {
        &self.version
    }

    fn programs(&self) -> Result<Arc<Programs>, ReadError> {
        self.reader.programs()
    }

    fn coverage(&self) -> Result<Coverage, ReadError> {
        self.reader.coverage()
    }

    fn packages(&self) -> Result<Arc<[Package]>, ReadError> {
        self.reader.packages()
    }

    fn interfaces(&self) -> Result<Arc<[InterfaceFact]>, ReadError> {
        self.reader.interfaces()
    }

    fn file(&self, path: &RelativePath) -> Result<Option<FileRow>, ReadError> {
        self.reader.file(path)
    }

    fn facts(&self, file: FileId) -> Result<Option<Arc<FileFacts>>, ReadError> {
        self.reader.facts(file)
    }

    fn skeleton(&self, file: FileId) -> Result<Option<Arc<Skeleton>>, ReadError> {
        self.reader.skeleton(file)
    }

    fn files(&self, after: Option<&RelativePath>, most: usize) -> Result<Page<FileRow>, ReadError> {
        self.reader.files(after, most)
    }

    fn files_of(&self, module: &FileModule) -> Result<Vec<FileRow>, ReadError> {
        self.reader.files_of(module)
    }

    fn declarations_named(
        &self,
        name: &str,
        most: usize,
    ) -> Result<Page<DeclarationRow>, ReadError> {
        self.reader.declarations_named(name, most)
    }

    fn declarations_starting(
        &self,
        prefix: &str,
        most: usize,
    ) -> Result<Page<DeclarationRow>, ReadError> {
        self.reader.declarations_starting(prefix, most)
    }

    fn declaration(&self, id: SymbolId) -> Result<Option<DeclarationRow>, ReadError> {
        self.reader.declaration(id)
    }

    fn declaration_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Option<DeclarationRow>, ReadError> {
        self.reader.declaration_at(path, offset)
    }

    fn members(&self, container: SymbolId) -> Result<Vec<DeclarationRow>, ReadError> {
        self.reader.members(container)
    }

    fn implementations_of(&self, type_or_contract: &str) -> Result<Vec<DeclarationRow>, ReadError> {
        self.reader.implementations_of(type_or_contract)
    }

    fn subtypes_of(&self, name: &str) -> Result<Vec<DeclarationRow>, ReadError> {
        self.reader.subtypes_of(name)
    }

    fn imports(&self, file: FileId) -> Result<Arc<[Import]>, ReadError> {
        self.reader.imports(file)
    }

    fn imports_from(&self, first: &str, most: usize) -> Result<Page<ImportRow>, ReadError> {
        self.reader.imports_from(first, most)
    }

    fn reference(&self, id: ReferenceId) -> Result<Option<ReferenceRow>, ReadError> {
        self.reader.reference(id)
    }

    fn references_named(
        &self,
        name: &str,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<ReferenceRow>, ReadError> {
        self.reader.references_named(name, after, most)
    }

    fn references_from(
        &self,
        source: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<ReferenceRow>, ReadError> {
        self.reader.references_from(source, after, most)
    }

    fn reference_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Option<ReferenceRow>, ReadError> {
        self.reader.reference_at(path, offset)
    }

    fn local_at(&self, path: &RelativePath, offset: u32) -> Result<Option<Local>, ReadError> {
        self.reader.local_at(path, offset)
    }

    fn aliases_of(&self, name: &str) -> Result<Vec<ImportRow>, ReadError> {
        self.reader.aliases_of(name)
    }

    fn bindings_from(&self, reference: ReferenceId) -> Result<Vec<Binding>, ReadError> {
        match self.words(reference)? {
            Some(words) => Ok(words.bindings.clone()),
            None => self.reader.bindings_from(reference),
        }
    }

    fn moved(&self, reference: ReferenceId) -> Result<Option<Moved>, ReadError> {
        match self.words(reference)? {
            Some(words) => Ok(words.moved.clone()),
            None => self.reader.moved(reference),
        }
    }

    fn bindings_to(
        &self,
        target: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<Binding>, ReadError> {
        let own = |after, most| self.reader.bindings_to(target, after, most);
        let Some(base) = &self.base else {
            return own(after, most);
        };
        let own = own(after, usize::MAX)?.rows;
        let bound = base.bound(self.reader, target)?;
        let bound = bound.iter().filter(|one| Some(one.reference) > after);
        let mut all: Vec<Binding> = own.into_iter().chain(bound.cloned()).collect();
        all.sort_by_key(|binding| binding.reference);
        Ok(whole_references(all, most))
    }

    fn gaps(&self, scope: GapScope, most: usize) -> Result<Vec<Gap>, ReadError> {
        self.reader.gaps(scope, most)
    }

    fn mentions(&self, name: &str, most: usize) -> Result<Page<RelativePath>, ReadError> {
        self.reader.mentions(name, most)
    }

    fn wordless(&self) -> Result<Vec<RelativePath>, ReadError> {
        self.reader.wordless()
    }

    fn search(
        &self,
        words: &[String],
        most: usize,
    ) -> Result<Vec<(DeclarationRow, f64)>, ReadError> {
        self.reader.search(words, most)
    }

    fn observations(&self, target: SymbolId, most: usize) -> Result<Vec<Observation>, ReadError> {
        let mut runs = self.reader.observations(target, most)?;
        if let Some(base) = &self.base
            && let Some(before) = base.before(self.reader, target)?
        {
            let left = most.saturating_sub(runs.len());
            let more = base.reader.observations(before, left)?;
            runs.extend(more.into_iter().map(|run| Observation { target, ..run }));
        }
        Ok(runs)
    }

    fn resolved(&self, reference: ReferenceId) -> Result<Option<Resolution>, ReadError> {
        match (&self.base, self.words(reference)?) {
            (Some(base), Some(_)) => Ok(base.kept.borrow().get(&reference).cloned()),
            _ => self.reader.resolved(reference),
        }
    }

    /// What rests on the revision is no knowledge of the local files alone, and is kept here only.
    fn keep(&self, resolution: &Resolution) -> Result<(), ReadError> {
        match (&self.base, self.words(resolution.reference)?) {
            (Some(base), Some(_)) => {
                let mut kept = base.kept.borrow_mut();
                kept.insert(resolution.reference, resolution.clone());
                Ok(())
            }
            _ => self.reader.keep(resolution),
        }
    }
}
