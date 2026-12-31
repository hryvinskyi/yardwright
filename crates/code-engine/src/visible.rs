//! A graph as a caller sees it of whom a part is closed.

mod conditions;
pub(crate) mod pages;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::facts::{FileFacts, FileModule, Import, Local, Skeleton};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::interfaces::{InterfaceFact, Protocol, Side};
use yw_code_model::names::{Directory, RelativePath};
use yw_code_model::packages::{Dependency, Package};
use yw_code_model::reader::{
    Binding, BindingTarget, Coverage, DeclarationRow, FileId, FileRow, GapScope, GraphReader,
    ImportRow, Moved, Observation, Page, Programs, ReadError, ReferenceId, ReferenceRow,
    Resolution, SourceFile, SymbolId,
};
use yw_code_model::snapshot::Version;

use crate::error::EngineError;
use crate::scope::{Scope, is_everything, lies_in};
use conditions::Parents;
use pages::{Weighed, first_of, read_more, read_on, whole_references};

/// How many files are read at once where all of them are.
const FILES_AT_ONCE: usize = 1000;

/// A graph without what a caller may not read. Every answer is the one of a graph that never held
/// it: nothing is counted, named or hinted at.
///
/// What was found out over the whole graph is kept there for those who may read all of it. For
/// others it is found out again over what they see, and is kept here only.
pub struct Visible<'a, R: ?Sized> {
    reader: &'a R,
    /// The part that is seen; none when all of the repository is.
    part: Option<Part>,
}

/// What is open of a repository, and what is known of it already.
struct Part {
    open: BTreeSet<Directory>,
    /// The files that are open, as they are seen.
    files: RefCell<BTreeMap<FileId, Arc<SourceFile>>>,
    /// Whether these are all of them.
    has_all: Cell<bool>,
    parents: OnceCell<Parents>,
    packages: OnceCell<Arc<[Package]>>,
    interfaces: OnceCell<Arc<[InterfaceFact]>>,
    kept: RefCell<BTreeMap<ReferenceId, Resolution>>,
}

impl<'a, R: GraphReader + ?Sized> Visible<'a, R> {
    /// The graph of a repository as this scope shows it, if the repository has one.
    ///
    /// # Errors
    /// [`EngineError::NoSuchRepository`] when there is no graph, or nothing of the repository is
    /// open. Which of the two it is does not follow from the error.
    pub fn of(reader: Option<&'a R>, scope: &Scope) -> Result<Self, EngineError> {
        let reader = reader.filter(|reader| scope.reads(&reader.version().repository));
        let reader = reader.ok_or(EngineError::NoSuchRepository)?;
        let open = scope.directories(&reader.version().repository);
        let part = (!is_everything(&open)).then(|| Part {
            open,
            files: RefCell::default(),
            has_all: Cell::new(false),
            parents: OnceCell::new(),
            packages: OnceCell::new(),
            interfaces: OnceCell::new(),
            kept: RefCell::default(),
        });
        Ok(Self { reader, part })
    }
}

/// Goes through every file of a graph.
fn each_file<R: GraphReader + ?Sized>(
    reader: &R,
    mut then: impl FnMut(&FileRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let mut after = None;
    loop {
        let page = reader.files(after.as_ref(), FILES_AT_ONCE)?;
        after = page.rows.last().map(|row| row.file.path.clone());
        page.rows.iter().try_for_each(&mut then)?;
        if !page.more || after.is_none() {
            return Ok(());
        }
    }
}

/// A row that says which file it is of.
trait OfFile {
    fn file_mut(&mut self) -> &mut Arc<SourceFile>;
}

impl OfFile for FileRow {
    fn file_mut(&mut self) -> &mut Arc<SourceFile> {
        &mut self.file
    }
}

impl OfFile for DeclarationRow {
    fn file_mut(&mut self) -> &mut Arc<SourceFile> {
        &mut self.file
    }
}

impl OfFile for ReferenceRow {
    fn file_mut(&mut self) -> &mut Arc<SourceFile> {
        &mut self.file
    }
}

impl OfFile for ImportRow {
    fn file_mut(&mut self) -> &mut Arc<SourceFile> {
        &mut self.file
    }
}

impl Part {
    fn holds(&self, path: &RelativePath) -> bool {
        self.open.iter().any(|directory| directory.holds(path))
    }

    /// Whether a directory is open or holds one that is.
    fn leads_to_open(&self, directory: &Directory) -> bool {
        let is_met = |open| lies_in(directory, open) || lies_in(open, directory);
        self.open.iter().any(is_met)
    }

    /// Whether the file of an id is open. An id that the graph does not have is not.
    fn has<R: GraphReader + ?Sized>(&self, reader: &R, id: FileId) -> Result<bool, ReadError> {
        if self.files.borrow().contains_key(&id) {
            return Ok(true);
        }
        if !self.has_all.get() {
            each_file(reader, |row| {
                self.file(reader, &row.file)?;
                Ok(())
            })?;
            self.has_all.set(true);
        }
        Ok(self.files.borrow().contains_key(&id))
    }

    /// A file as it is seen; none when it is closed.
    fn file<R: GraphReader + ?Sized>(
        &self,
        reader: &R,
        file: &Arc<SourceFile>,
    ) -> Result<Option<Arc<SourceFile>>, ReadError> {
        if !self.holds(&file.path) {
            return Ok(None);
        }
        if let Some(known) = self.files.borrow().get(&file.id) {
            return Ok(Some(Arc::clone(known)));
        }
        let seen = if file.conditions.is_empty() {
            Arc::clone(file)
        } else {
            // A closed file may have put them on it.
            Arc::new(SourceFile {
                conditions: self.parents(reader)?.conditions(&file.module),
                ..SourceFile::clone(file)
            })
        };
        let mut files = self.files.borrow_mut();
        files.insert(file.id, Arc::clone(&seen));
        Ok(Some(seen))
    }

    /// A row as it is seen; none when its file is closed.
    fn row<R: GraphReader + ?Sized, T: OfFile>(
        &self,
        reader: &R,
        mut row: T,
    ) -> Result<Option<T>, ReadError> {
        let seen = self.file(reader, row.file_mut())?;
        Ok(seen.map(|file| {
            *row.file_mut() = file;
            row
        }))
    }

    fn rows<R: GraphReader + ?Sized, T: OfFile>(
        &self,
        reader: &R,
        rows: Vec<T>,
    ) -> Result<Vec<T>, ReadError> {
        let seen = rows.into_iter().map(|row| self.row(reader, row));
        seen.filter_map(Result::transpose).collect()
    }

    /// Whether both ends of a binding are open and it holds. One that leads out of the repository has
    /// one end.
    fn binds<R: GraphReader + ?Sized>(
        &self,
        reader: &R,
        binding: &Binding,
    ) -> Result<bool, ReadError> {
        Ok(self.has(reader, binding.reference.file)?
            && reader.moved(binding.reference)?.is_none()
            && match &binding.target {
                BindingTarget::Here(target) => self.has(reader, target.file)?,
                BindingTarget::Outside(_) => true,
            })
    }

    fn bindings<R: GraphReader + ?Sized>(
        &self,
        reader: &R,
        rows: Vec<Binding>,
    ) -> Result<Vec<Binding>, ReadError> {
        let mut seen = Vec::new();
        for binding in rows {
            if self.binds(reader, &binding)? {
                seen.push(binding);
            }
        }
        Ok(seen)
    }

    /// The gaps of open files. One of no file may be of a closed one.
    fn gaps(&self, mut gaps: Vec<Gap>) -> Vec<Gap> {
        gaps.retain(|gap| gap.path.as_ref().is_some_and(|path| self.holds(path)));
        gaps
    }

    /// How well the open files are covered. What builds say of them is not counted: it may be about
    /// closed ones.
    fn coverage<R: GraphReader + ?Sized>(&self, reader: &R) -> Result<Coverage, ReadError> {
        let gaps = self.gaps(reader.gaps(GapScope::Everything, usize::MAX)?);
        let mut unread: BTreeSet<RelativePath> =
            gaps.iter().filter_map(|gap| gap.path.clone()).collect();
        let broken = gaps
            .into_iter()
            .filter(|gap| gap.reason == GapReason::GrammarError);
        let broken: BTreeSet<RelativePath> = broken.filter_map(|gap| gap.path).collect();
        let mut coverage = Coverage::default();
        each_file(reader, |row| {
            let file = &row.file;
            if self.holds(&file.path) {
                unread.remove(&file.path);
                let languages = &mut coverage.languages;
                let language = languages.entry(file.language.clone()).or_default();
                if broken.contains(&file.path) {
                    language.syntax += 1;
                } else {
                    language.declared += 1;
                }
            }
            Ok(())
        })?;
        coverage.unread = u64::try_from(unread.len()).unwrap_or(u64::MAX);
        Ok(coverage)
    }

    fn parents<R: GraphReader + ?Sized>(&self, reader: &R) -> Result<&Parents, ReadError> {
        if let Some(known) = self.parents.get() {
            return Ok(known);
        }
        let mut parents = Parents::default();
        each_file(reader, |row| {
            if self.holds(&row.file.path)
                && let Some(skeleton) = reader.skeleton(row.file.id)?
            {
                parents.add(&row.file.module, &skeleton.children);
            }
            Ok(())
        })?;
        Ok(self.parents.get_or_init(|| parents))
    }

    /// A package without what lies beside it. Its version and those of the lock file may stand in a
    /// file that is closed, and nothing says where they stand.
    fn package(&self, package: &Package, is_seen: impl Fn(&Directory) -> bool) -> Package {
        let mut seen = package.clone();
        seen.version = None;
        seen.roots
            .retain(|root| self.leads_to_open(&root.directory));
        seen.dependencies.retain(|one| self.holds(&one.manifest));
        for one in &mut seen.dependencies {
            let Dependency { locked, local, .. } = one;
            locked.clear();
            *local = local.take().filter(|directory| is_seen(directory));
        }
        seen
    }

    fn packages(&self, all: &[Package]) -> Arc<[Package]> {
        let seen = || all.iter().filter(|one| self.holds(&one.manifest));
        seen()
            .map(|package| {
                let is_it = |one: &Package, directory: &Directory| {
                    one.directory == *directory && one.ecosystem == package.ecosystem
                };
                self.package(package, |directory| seen().any(|one| is_it(one, directory)))
            })
            .collect()
    }

    /// What open documents say. The code that serves an operation may be closed, so that it is not
    /// said of any whether there is some.
    fn interfaces(&self, all: &[InterfaceFact]) -> Arc<[InterfaceFact]> {
        let seen = all.iter().filter(|fact| self.holds(&fact.document));
        seen.map(|fact| InterfaceFact {
            side: match (fact.protocol, fact.side) {
                (Protocol::Http, Side::Provides) => Side::Unstated,
                (Protocol::Http | Protocol::Events, side) => side,
            },
            handler: None,
            ..fact.clone()
        })
        .collect()
    }
}

/// What is known of the runs of a definition when the names of the tests may be those of closed
/// code: runs that differ by nothing else are one.
fn nameless(runs: Vec<Observation>) -> Vec<Observation> {
    let mut seen: Vec<Observation> = Vec::new();
    for run in runs {
        let run = Observation { test: None, ..run };
        if !seen.contains(&run) {
            seen.push(run);
        }
    }
    seen
}

impl<R: GraphReader + ?Sized> GraphReader for Visible<'_, R> {
    fn version(&self) -> &Version {
        self.reader.version()
    }

    fn programs(&self) -> Result<Arc<Programs>, ReadError> {
        self.reader.programs()
    }

    fn coverage(&self) -> Result<Coverage, ReadError> {
        match &self.part {
            None => self.reader.coverage(),
            Some(part) => part.coverage(self.reader),
        }
    }

    fn packages(&self) -> Result<Arc<[Package]>, ReadError> {
        let all = self.reader.packages()?;
        Ok(self.part.as_ref().map_or_else(
            || Arc::clone(&all),
            |part| Arc::clone(part.packages.get_or_init(|| part.packages(&all))),
        ))
    }

    fn interfaces(&self) -> Result<Arc<[InterfaceFact]>, ReadError> {
        let all = self.reader.interfaces()?;
        Ok(self.part.as_ref().map_or_else(
            || Arc::clone(&all),
            |part| Arc::clone(part.interfaces.get_or_init(|| part.interfaces(&all))),
        ))
    }

    fn file(&self, path: &RelativePath) -> Result<Option<FileRow>, ReadError> {
        self.one_at(path, || self.reader.file(path))
    }

    fn facts(&self, file: FileId) -> Result<Option<Arc<FileFacts>>, ReadError> {
        if self.has(file)? {
            self.reader.facts(file)
        } else {
            Ok(None)
        }
    }

    fn skeleton(&self, file: FileId) -> Result<Option<Arc<Skeleton>>, ReadError> {
        if self.has(file)? {
            self.reader.skeleton(file)
        } else {
            Ok(None)
        }
    }

    fn files(&self, after: Option<&RelativePath>, most: usize) -> Result<Page<FileRow>, ReadError> {
        let Some(part) = &self.part else {
            return self.reader.files(after, most);
        };
        read_on(
            after.cloned(),
            most,
            |after, most| self.reader.files(after, most),
            |row| row.file.path.clone(),
            |row| part.row(self.reader, row),
        )
    }

    fn files_of(&self, module: &FileModule) -> Result<Vec<FileRow>, ReadError> {
        self.all(self.reader.files_of(module)?)
    }

    fn declarations_named(
        &self,
        name: &str,
        most: usize,
    ) -> Result<Page<DeclarationRow>, ReadError> {
        self.page(most, |most| self.reader.declarations_named(name, most))
    }

    fn declarations_starting(
        &self,
        prefix: &str,
        most: usize,
    ) -> Result<Page<DeclarationRow>, ReadError> {
        self.page(most, |most| self.reader.declarations_starting(prefix, most))
    }

    fn declaration(&self, id: SymbolId) -> Result<Option<DeclarationRow>, ReadError> {
        self.one(self.reader.declaration(id)?)
    }

    fn declaration_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Option<DeclarationRow>, ReadError> {
        self.one_at(path, || self.reader.declaration_at(path, offset))
    }

    fn members(&self, container: SymbolId) -> Result<Vec<DeclarationRow>, ReadError> {
        self.all(self.reader.members(container)?)
    }

    fn implementations_of(&self, type_or_contract: &str) -> Result<Vec<DeclarationRow>, ReadError> {
        self.all(self.reader.implementations_of(type_or_contract)?)
    }

    fn subtypes_of(&self, name: &str) -> Result<Vec<DeclarationRow>, ReadError> {
        self.all(self.reader.subtypes_of(name)?)
    }

    fn imports(&self, file: FileId) -> Result<Arc<[Import]>, ReadError> {
        if self.has(file)? {
            self.reader.imports(file)
        } else {
            Ok(Arc::new([]))
        }
    }

    fn imports_from(&self, first: &str, most: usize) -> Result<Page<ImportRow>, ReadError> {
        self.page(most, |most| self.reader.imports_from(first, most))
    }

    fn reference(&self, id: ReferenceId) -> Result<Option<ReferenceRow>, ReadError> {
        self.one(self.reader.reference(id)?)
    }

    fn references_named(
        &self,
        name: &str,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<ReferenceRow>, ReadError> {
        self.references(after, most, |after, most| {
            self.reader.references_named(name, after, most)
        })
    }

    fn references_from(
        &self,
        source: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<ReferenceRow>, ReadError> {
        self.references(after, most, |after, most| {
            self.reader.references_from(source, after, most)
        })
    }

    fn reference_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Option<ReferenceRow>, ReadError> {
        self.one_at(path, || self.reader.reference_at(path, offset))
    }

    fn local_at(&self, path: &RelativePath, offset: u32) -> Result<Option<Local>, ReadError> {
        if self.holds(path) {
            self.reader.local_at(path, offset)
        } else {
            Ok(None)
        }
    }

    fn aliases_of(&self, name: &str) -> Result<Vec<ImportRow>, ReadError> {
        self.all(self.reader.aliases_of(name)?)
    }

    fn bindings_from(&self, reference: ReferenceId) -> Result<Vec<Binding>, ReadError> {
        let bindings = self.reader.bindings_from(reference)?;
        match &self.part {
            None => Ok(bindings),
            Some(part) => part.bindings(self.reader, bindings),
        }
    }

    /// What changed may be closed. So nothing is said of it, and a binding that it touches is not
    /// given.
    fn moved(&self, reference: ReferenceId) -> Result<Option<Moved>, ReadError> {
        match &self.part {
            None => self.reader.moved(reference),
            Some(_) => Ok(None),
        }
    }

    fn bindings_to(
        &self,
        target: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<Binding>, ReadError> {
        let Some(part) = &self.part else {
            return self.reader.bindings_to(target, after, most);
        };
        let mut after = after;
        let mut seen: Vec<Binding> = Vec::new();
        loop {
            // One more than asked for, so that the last page is known to be the last.
            let page = self
                .reader
                .bindings_to(target, after, most.saturating_add(1))?;
            after = page.rows.last().map(|binding| binding.reference);
            let is_last = !page.more || after.is_none();
            seen.extend(part.bindings(self.reader, page.rows)?);
            let page = whole_references(seen.clone(), most);
            if is_last || page.more {
                return Ok(page);
            }
        }
    }

    fn gaps(&self, scope: GapScope, most: usize) -> Result<Vec<Gap>, ReadError> {
        let Some(part) = &self.part else {
            return self.reader.gaps(scope, most);
        };
        first_of(
            most,
            |most| self.reader.gaps(scope.clone(), most),
            |gaps| Ok(part.gaps(gaps)),
        )
    }

    fn mentions(&self, name: &str, most: usize) -> Result<Page<RelativePath>, ReadError> {
        let Some(part) = &self.part else {
            return self.reader.mentions(name, most);
        };
        read_more(
            most,
            |most| self.reader.mentions(name, most),
            |mut paths| {
                paths.retain(|path| part.holds(path));
                Ok(paths)
            },
        )
    }

    fn wordless(&self) -> Result<Vec<RelativePath>, ReadError> {
        let mut paths = self.reader.wordless()?;
        if let Some(part) = &self.part {
            paths.retain(|path| part.holds(path));
        }
        Ok(paths)
    }

    fn search(
        &self,
        words: &[String],
        most: usize,
    ) -> Result<Vec<(DeclarationRow, f64)>, ReadError> {
        let Some(part) = &self.part else {
            return self.reader.search(words, most);
        };
        let mut weighed = Weighed::default();
        for word in words {
            let found = self.reader.search(std::slice::from_ref(word), usize::MAX)?;
            for (row, _) in found {
                if let Some(row) = part.row(self.reader, row)? {
                    weighed.add(row);
                }
            }
        }
        Ok(weighed.first(most))
    }

    fn observations(&self, target: SymbolId, most: usize) -> Result<Vec<Observation>, ReadError> {
        if self.part.is_none() {
            return self.reader.observations(target, most);
        }
        if !self.has(target.file)? {
            return Ok(Vec::new());
        }
        first_of(
            most,
            |most| self.reader.observations(target, most),
            |runs| Ok(nameless(runs)),
        )
    }

    fn resolved(&self, reference: ReferenceId) -> Result<Option<Resolution>, ReadError> {
        self.part.as_ref().map_or_else(
            || self.reader.resolved(reference),
            |part| Ok(part.kept.borrow().get(&reference).cloned()),
        )
    }

    fn keep(&self, resolution: &Resolution) -> Result<(), ReadError> {
        let Some(part) = &self.part else {
            return self.reader.keep(resolution);
        };
        let mut kept = part.kept.borrow_mut();
        kept.insert(resolution.reference, resolution.clone());
        Ok(())
    }
}

impl<R: GraphReader + ?Sized> Visible<'_, R> {
    fn holds(&self, path: &RelativePath) -> bool {
        self.part.as_ref().is_none_or(|part| part.holds(path))
    }

    fn has(&self, file: FileId) -> Result<bool, ReadError> {
        match &self.part {
            None => Ok(true),
            Some(part) => part.has(self.reader, file),
        }
    }

    fn one<T: OfFile>(&self, row: Option<T>) -> Result<Option<T>, ReadError> {
        match (&self.part, row) {
            (Some(part), Some(row)) => part.row(self.reader, row),
            (_, row) => Ok(row),
        }
    }

    /// The row at a place, for which a graph is asked only when the file is open.
    fn one_at<T: OfFile>(
        &self,
        path: &RelativePath,
        ask: impl FnOnce() -> Result<Option<T>, ReadError>,
    ) -> Result<Option<T>, ReadError> {
        if self.holds(path) {
            self.one(ask()?)
        } else {
            Ok(None)
        }
    }

    fn all<T: OfFile>(&self, rows: Vec<T>) -> Result<Vec<T>, ReadError> {
        match &self.part {
            None => Ok(rows),
            Some(part) => part.rows(self.reader, rows),
        }
    }

    fn page<T: OfFile>(
        &self,
        most: usize,
        ask: impl Fn(usize) -> Result<Page<T>, ReadError>,
    ) -> Result<Page<T>, ReadError> {
        match &self.part {
            None => ask(most),
            Some(part) => read_more(most, ask, |rows| part.rows(self.reader, rows)),
        }
    }

    fn references(
        &self,
        after: Option<ReferenceId>,
        most: usize,
        ask: impl Fn(Option<ReferenceId>, usize) -> Result<Page<ReferenceRow>, ReadError>,
    ) -> Result<Page<ReferenceRow>, ReadError> {
        match &self.part {
            None => ask(after, most),
            Some(part) => read_on(
                after,
                most,
                |after, most| ask(after.copied(), most),
                ReferenceRow::id,
                |row| part.row(self.reader, row),
            ),
        }
    }
}
