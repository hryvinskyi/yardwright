//! The only way from a question to the graph: whatever is asked is written down, found or not.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use yw_code_model::facts::{
    Declaration, DeclarationKind, FileFacts, FileModule, Import, Local, ModuleRef, Skeleton,
};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::interfaces::InterfaceFact;
use yw_code_model::names::{Directory, RelativePath};
use yw_code_model::packages::Package;
use yw_code_model::place::{Site, Span};
use yw_code_model::reader::{
    Binding, Budget, DeclarationRow, FileId, FileRow, GapScope, GraphReader, ImportRow,
    ModuleDigest, Moved, Observation, Page, Programs, ReadError, ReferenceId, ReferenceRow,
    Resolution, SourceFile, SymbolAddressDigest, SymbolId, Used,
};
use yw_code_model::recent::Recent;
use yw_code_model::snapshot::Version;

use crate::error::EngineError;
use crate::inside::modules_around;
use crate::memory::{Beside, Hiding, Holding, Memory, Namesakes};
use crate::reached::reached_from;

/// The most declarations of one name that are looked at. A name that has more is settled by none of
/// them.
pub(crate) const MOST_NAMESAKES: usize = 500;

/// The most gaps of one file or one declaration that are looked at.
const MOST_GAPS: usize = 1000;

/// The most gaps of a whole graph that are looked at.
const MOST_GAPS_OF_ALL: usize = 20_000;

/// How many files are read at once where all of them are.
const FILES_AT_ONCE: usize = 1000;

/// How many files are read at once where those of one directory are.
const BESIDE_AT_ONCE: usize = 100;

/// How many references of one declaration are read at once.
const REFERENCES_AT_ONCE: usize = 1000;

/// Reads a graph for one question, writes down everything the question rests on, and ends it when
/// its budget does.
///
/// What was read is kept until the question ends, so that nothing is asked for twice. What other
/// questions to the same graph read is taken from their memory, and is asked for and written down all
/// the same.
pub(crate) struct Lookups<'a, R: ?Sized> {
    reader: &'a R,
    memory: Rc<Memory>,
    budget: &'a dyn Budget,
    used: RefCell<BTreeSet<Used>>,
    /// How often the graph was asked, and so whether the question has to end.
    looks: Cell<usize>,
    lines: RefCell<BTreeMap<RelativePath, Arc<FileRow>>>,
    programs: Known<(), Arc<Programs>>,
    packages: Known<(), Arc<[Package]>>,
    /// The documents of which some operation is known.
    documents: Known<(), Arc<BTreeSet<RelativePath>>>,
    unread_documents: Known<(), Arc<UnreadDocuments>>,
    files_of: Known<ModuleDigest, Arc<[FileRow]>>,
    facts: Known<FileId, Option<Arc<FileFacts>>>,
    skeletons: Known<FileId, Option<Arc<Skeleton>>>,
    imports: Known<FileId, Arc<[Import]>>,
    hidden: Known<FileId, Arc<Hiding>>,
    named: Known<String, Arc<Namesakes>>,
    declarations: Known<SymbolId, Option<Arc<DeclarationRow>>>,
    members: Known<SymbolId, Arc<[Arc<DeclarationRow>]>>,
    implementations: Known<String, Arc<[Arc<DeclarationRow>]>>,
    subtypes: Known<String, Arc<[Arc<DeclarationRow>]>>,
    aliases: Known<String, Arc<[ImportRow]>>,
    holding: Known<SymbolId, Arc<Holding>>,
}

/// Answers of a graph that one question got already.
struct Known<K, V>(RefCell<BTreeMap<K, V>>);

impl<K: Ord, V: Clone> Known<K, V> {
    const fn new() -> Self {
        Self(RefCell::new(BTreeMap::new()))
    }

    fn or_else(
        &self,
        key: K,
        ask: impl FnOnce() -> Result<V, EngineError>,
    ) -> Result<V, EngineError> {
        if let Some(known) = self.0.borrow().get(&key) {
            return Ok(known.clone());
        }
        let answer = ask()?;
        self.0.borrow_mut().insert(key, answer.clone());
        Ok(answer)
    }
}

/// The documents that may describe operations which are not known, each with all that is not known of
/// it.
pub(crate) type UnreadDocuments = BTreeMap<RelativePath, Vec<Gap>>;

/// Ends a question whose budget has ended. Work that asks a graph for nothing calls this itself.
pub(crate) fn go_on(budget: &dyn Budget) -> Result<(), EngineError> {
    budget
        .stop()
        .map_or(Ok(()), |reason| Err(EngineError::Stopped(reason)))
}

impl<'a, R: GraphReader + ?Sized> Lookups<'a, R> {
    /// Asks a graph of which the memory holds nothing but its own answers.
    pub const fn new(reader: &'a R, budget: &'a dyn Budget, memory: Rc<Memory>) -> Self {
        Self {
            reader,
            memory,
            budget,
            used: RefCell::new(BTreeSet::new()),
            looks: Cell::new(0),
            lines: RefCell::new(BTreeMap::new()),
            programs: Known::new(),
            packages: Known::new(),
            documents: Known::new(),
            unread_documents: Known::new(),
            files_of: Known::new(),
            facts: Known::new(),
            skeletons: Known::new(),
            imports: Known::new(),
            hidden: Known::new(),
            named: Known::new(),
            declarations: Known::new(),
            members: Known::new(),
            implementations: Known::new(),
            subtypes: Known::new(),
            aliases: Known::new(),
            holding: Known::new(),
        }
    }

    /// The same graph for another question, with the same memory and nothing written down yet.
    pub fn apart(&self) -> Self {
        Self::new(self.reader, self.budget, Rc::clone(&self.memory))
    }

    /// Ends a question by which it was found out what holds a type.
    pub fn end_for(self, holding: &mut Holding) {
        holding.looks = holding.looks.saturating_add(self.looks.get());
        holding.used.append(&mut self.used.into_inner());
    }

    /// The reader, for a question that rests on these. Nothing else here gives it.
    fn ask(&self, used: impl IntoIterator<Item = Used>) -> Result<&'a R, EngineError> {
        self.looks.set(self.looks.get().saturating_add(1));
        go_on(self.budget)?;
        self.write_down(used);
        Ok(self.reader)
    }

    fn write_down(&self, used: impl IntoIterator<Item = Used>) {
        let used = used.into_iter().collect();
        self.memory.note(&used);
        self.used.borrow_mut().extend(used);
    }

    /// What the graph says of a key, out of the memory when it is there. That the question rests on it
    /// is written down first, so that it is no matter who read it.
    fn remembered<K: Ord, V: Clone>(
        &self,
        used: impl IntoIterator<Item = Used>,
        memory: &Recent<K, V>,
        key: K,
        read: impl FnOnce(&'a R) -> Result<V, ReadError>,
    ) -> Result<V, EngineError> {
        let reader = self.ask(used)?;
        Ok(memory.or_read(key, || read(reader))?)
    }

    /// Writes down the file that a row came from: its facts, and the module, since the files above
    /// put conditions on it.
    fn saw(&self, file: &SourceFile) {
        self.write_down([
            Used::File(file.path.clone()),
            Used::Module(ModuleDigest::of(&file.module)),
        ]);
    }

    fn saw_all(
        &self,
        rows: &[Arc<DeclarationRow>],
        fits: impl Fn(&DeclarationRow) -> bool,
    ) -> Vec<Arc<DeclarationRow>> {
        let fitting = rows.iter().filter(|row| fits(row));
        fitting
            .map(|row| {
                self.saw(&row.file);
                Arc::clone(row)
            })
            .collect()
    }

    /// What was kept of the same question, if it still holds.
    pub fn kept(&self, reference: ReferenceId) -> Result<Option<Resolution>, EngineError> {
        Ok(self.ask([])?.resolved(reference)?)
    }

    /// Ends a question and gives everything that its answer rests on.
    pub fn rested_on(self) -> BTreeSet<Used> {
        self.used.into_inner()
    }

    /// Ends a question: its answer gets everything it rests on and is offered to be kept.
    pub fn keep(self, mut resolution: Resolution) -> Result<Resolution, EngineError> {
        let reader = self.reader;
        resolution.used = self.rested_on();
        reader.keep(&resolution)?;
        Ok(resolution)
    }

    pub fn version(&self) -> &'a Version {
        self.reader.version()
    }

    /// The programs outside that gave facts. An answer rests on them through the files that it saw, whose
    /// facts are others once another program gives them. No budget ends it: the reader knows them all
    /// along.
    pub fn programs(&self) -> Result<Arc<Programs>, EngineError> {
        self.programs.or_else((), || Ok(self.reader.programs()?))
    }

    pub fn packages(&self) -> Result<Arc<[Package]>, EngineError> {
        self.packages
            .or_else((), || Ok(self.ask([Used::Packages])?.packages()?))
    }

    /// The directories of the packages here that a package is built from, its own among them.
    pub fn reached_by(&self, package: &Package) -> Result<Arc<BTreeSet<Directory>>, EngineError> {
        let packages = self.packages()?;
        let key = (package.ecosystem.clone(), package.directory.clone());
        self.memory
            .reached
            .or_read(key, || Ok(Arc::new(reached_from(&packages, package))))
    }

    pub fn file(&self, path: &RelativePath) -> Result<Option<Arc<FileRow>>, EngineError> {
        let used = Used::File(path.clone());
        let files = &self.memory.files;
        let row = self.remembered([used], files, path.clone(), |reader| {
            Ok(reader.file(path)?.map(Arc::new))
        })?;
        if let Some(row) = &row {
            self.saw(&row.file);
        }
        Ok(row)
    }

    /// The place of some bytes of a file; none when the file does not have them.
    pub fn site(&self, path: &RelativePath, span: Span) -> Result<Option<Site>, EngineError> {
        if !self.lines.borrow().contains_key(path) {
            let Some(row) = self.file(path)? else {
                return Ok(None);
            };
            self.lines.borrow_mut().insert(path.clone(), row);
        }
        let lines = self.lines.borrow();
        let place = lines.get(path).and_then(|row| row.lines.place(span.start));
        Ok(place.map(|place| Site { span, place }))
    }

    pub fn facts(&self, file: &SourceFile) -> Result<Option<Arc<FileFacts>>, EngineError> {
        self.facts.or_else(file.id, || {
            let used = Used::File(file.path.clone());
            Ok(self.ask([used])?.facts(file.id)?)
        })
    }

    /// What stands where in a file.
    pub fn skeleton(&self, file: &SourceFile) -> Result<Option<Arc<Skeleton>>, EngineError> {
        self.skeletons.or_else(file.id, || {
            let used = Used::File(file.path.clone());
            let skeletons = &self.memory.skeletons;
            self.remembered([used], skeletons, file.id, |reader| {
                reader.skeleton(file.id)
            })
        })
    }

    pub fn files_of(&self, module: &FileModule) -> Result<Arc<[FileRow]>, EngineError> {
        let digest = ModuleDigest::of(module);
        self.files_of.or_else(digest, || {
            let used = Used::Module(digest);
            self.remembered([used], &self.memory.files_of, digest, |reader| {
                Ok(reader.files_of(module)?.into())
            })
        })
    }

    /// The files that stand directly in a directory, in the order of their paths. A question does not
    /// rest on this by itself: who asks writes down what is touched when it could be another.
    pub fn files_in(&self, directory: &Directory) -> Result<Arc<[Beside]>, EngineError> {
        self.ask([])?;
        self.memory.files_in.or_read(directory.clone(), || {
            let below = directory.path().map(|path| format!("{path}/"));
            // Names such as `tests-old` and `tests.rs` stand between a directory and what is in it.
            let is_behind = |path: &RelativePath| {
                let below = below.as_ref();
                !directory.holds(path) && below.is_some_and(|below| path.as_str() > below.as_str())
            };
            let mut found = Vec::new();
            let mut after = directory.path().cloned();
            loop {
                let page = self.ask([])?.files(after.as_ref(), BESIDE_AT_ONCE)?;
                let last = page.rows.last().map(|row| row.file.path.clone());
                let is_last = !page.more || last.as_ref().is_none_or(is_behind);
                for FileRow { file, .. } in page.rows {
                    if file.path.directory() != *directory {
                        continue;
                    }
                    let skeleton = self.memory.skeletons.or_read(file.id, || {
                        self.ask([])?.skeleton(file.id).map_err(EngineError::from)
                    })?;
                    let children = skeleton.map(|skeleton| children_of(&skeleton));
                    found.push(Beside { file, children });
                }
                if is_last {
                    return Ok(found.into());
                }
                after = last;
            }
        })
    }

    pub fn imports(&self, file: &SourceFile) -> Result<Arc<[Import]>, EngineError> {
        self.imports.or_else(file.id, || {
            let used = Used::File(file.path.clone());
            let imports = &self.memory.imports;
            self.remembered([used], imports, file.id, |reader| reader.imports(file.id))
        })
    }

    pub fn named(
        &self,
        name: &str,
        fits: impl Fn(&DeclarationRow) -> bool,
    ) -> Result<Namesakes, EngineError> {
        let all = self.named.or_else(name.to_owned(), || {
            let used = Used::Name(name.to_owned());
            let named = &self.memory.named;
            self.remembered([used], named, name.to_owned(), |reader| {
                let page = reader.declarations_named(name, MOST_NAMESAKES)?;
                Ok(Arc::new(Namesakes {
                    rows: page.rows.into_iter().map(Arc::new).collect(),
                    cut: page.more,
                }))
            })
        })?;
        Ok(Namesakes {
            rows: self.saw_all(&all.rows, fits),
            cut: all.cut,
        })
    }

    /// Up to `most` declarations of a name, or of the names that begin so, and whether there are
    /// more.
    pub fn all_named(
        &self,
        name: &str,
        is_beginning: bool,
        most: usize,
    ) -> Result<Namesakes, EngineError> {
        let reader = self.ask([Used::Name(name.to_owned())])?;
        let page = if is_beginning {
            reader.declarations_starting(name, most)?
        } else {
            reader.declarations_named(name, most)?
        };
        Ok(Namesakes {
            rows: self.saw_all(&shared(page.rows), |_| true),
            cut: page.more,
        })
    }

    /// The declarations whose names hold some of the words, each with its weight.
    pub fn search(
        &self,
        words: &[String],
        most: usize,
    ) -> Result<Vec<(DeclarationRow, f64)>, EngineError> {
        Ok(self.ask([])?.search(words, most)?)
    }

    /// Every file, in the order of the paths.
    pub fn files(&self) -> Result<Vec<FileRow>, EngineError> {
        let mut all: Vec<FileRow> = Vec::new();
        loop {
            let after = all.last().map(|row| row.file.path.clone());
            let page = self.ask([])?.files(after.as_ref(), FILES_AT_ONCE)?;
            let is_last = !page.more || page.rows.is_empty();
            all.extend(page.rows);
            if is_last {
                return Ok(all);
            }
        }
    }

    /// Everything that a file declares.
    pub fn declared_in(
        &self,
        file: &Arc<SourceFile>,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let Some(facts) = self.facts(file)? else {
            return Ok(Vec::new());
        };
        Ok(facts
            .declarations
            .iter()
            .filter_map(|declaration| {
                Some(Arc::new(DeclarationRow {
                    file: Arc::clone(file),
                    qualified: facts.qualified(declaration.id)?,
                    declaration: declaration.clone(),
                }))
            })
            .collect())
    }

    pub fn interfaces(&self) -> Result<Arc<[InterfaceFact]>, EngineError> {
        Ok(self.ask([])?.interfaces()?)
    }

    /// Whether a file is a document of which some operation is known.
    pub fn describes_operations(&self, path: &RelativePath) -> Result<bool, EngineError> {
        let documents = self.documents.or_else((), || {
            let all = self.interfaces()?;
            let documents = all.iter().map(|fact| fact.document.clone());
            Ok(Arc::new(documents.collect()))
        })?;
        Ok(documents.contains(path))
    }

    pub fn unread_documents(&self) -> Result<Arc<UnreadDocuments>, EngineError> {
        self.unread_documents.or_else((), || {
            let mut documents = UnreadDocuments::new();
            for gap in self.ask([])?.gaps(GapScope::Listed, usize::MAX)? {
                if let Some(path) = &gap.path {
                    documents.entry(path.clone()).or_default().push(gap);
                }
            }
            let hides = |gap: &Gap| gap.reason == GapReason::OperationsUnread;
            documents.retain(|_, gaps| gaps.iter().any(hides));
            Ok(Arc::new(documents))
        })
    }

    pub fn declaration(&self, id: SymbolId) -> Result<Option<Arc<DeclarationRow>>, EngineError> {
        self.declarations.or_else(id, || {
            let declarations = &self.memory.declarations;
            let row = self.remembered([], declarations, id, |reader| {
                Ok(reader.declaration(id)?.map(Arc::new))
            })?;
            if let Some(row) = &row {
                self.saw(&row.file);
            }
            Ok(row)
        })
    }

    pub fn members(
        &self,
        container: &DeclarationRow,
        fits: impl Fn(&Declaration) -> bool,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let rows = self.members.or_else(container.id(), || {
            let address = SymbolAddressDigest::of(&container.file.path, &container.qualified);
            let used = [
                Used::Members(address),
                Used::File(container.file.path.clone()),
            ];
            let members = &self.memory.members;
            self.remembered(used, members, container.id(), |reader| {
                Ok(shared(reader.members(container.id())?))
            })
        })?;
        Ok(self.saw_all(&rows, |row| fits(&row.declaration)))
    }

    /// The implementations that name a type or a contract so.
    pub fn implementations(
        &self,
        name: &str,
        fits: impl Fn(&Declaration) -> bool,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let rows = self.implementations.or_else(name.to_owned(), || {
            let used = Used::Name(name.to_owned());
            let implementations = &self.memory.implementations;
            self.remembered([used], implementations, name.to_owned(), |reader| {
                Ok(shared(reader.implementations_of(name)?))
            })
        })?;
        Ok(self.saw_all(&rows, |row| fits(&row.declaration)))
    }

    pub fn subtypes(&self, name: &str) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let rows = self.subtypes.or_else(name.to_owned(), || {
            let used = Used::Subtypes(name.to_owned());
            let subtypes = &self.memory.subtypes;
            self.remembered([used], subtypes, name.to_owned(), |reader| {
                Ok(shared(reader.subtypes_of(name)?))
            })
        })?;
        Ok(self.saw_all(&rows, |_| true))
    }

    /// The imports that may give a declaration of this name another one.
    pub fn aliases(&self, name: &str) -> Result<Arc<[ImportRow]>, EngineError> {
        self.aliases.or_else(name.to_owned(), || {
            let used = Used::Name(name.to_owned());
            let aliases = &self.memory.aliases;
            let rows = self.remembered([used], aliases, name.to_owned(), |reader| {
                Ok(reader.aliases_of(name)?.into())
            })?;
            for row in rows.iter() {
                self.saw(&row.file);
            }
            Ok(rows)
        })
    }

    /// What gives a type as a value, which `find` works out where no question did so before. Whoever
    /// found it, what it rests on is written down, and the budget is asked as often.
    pub fn holding(
        &self,
        of: SymbolId,
        find: impl FnOnce() -> Result<Holding, EngineError>,
    ) -> Result<Arc<Holding>, EngineError> {
        self.holding.or_else(of, || {
            let mut is_new = false;
            let holding = self.memory.holding.or_read(of, || {
                is_new = true;
                find().map(Arc::new)
            })?;
            let looks = if is_new { 0 } else { holding.looks };
            for _ in 0..looks {
                go_on(self.budget)?;
            }
            self.ask(holding.used.iter().cloned())?;
            Ok(holding)
        })
    }

    pub fn reference(&self, id: ReferenceId) -> Result<Option<ReferenceRow>, EngineError> {
        let row = self.ask([])?.reference(id)?;
        if let Some(row) = &row {
            self.saw(&row.file);
        }
        Ok(row)
    }

    pub fn references_named(
        &self,
        name: &str,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<ReferenceRow>, EngineError> {
        let used = Used::Name(name.to_owned());
        Ok(self.ask([used])?.references_named(name, after, most)?)
    }

    /// The references in a declaration, in the order of their places.
    pub fn references_from(&self, source: SymbolId) -> Result<Vec<ReferenceRow>, EngineError> {
        let mut all: Vec<ReferenceRow> = Vec::new();
        loop {
            let after = all.last().map(ReferenceRow::id);
            let page = self
                .ask([])?
                .references_from(source, after, REFERENCES_AT_ONCE)?;
            let is_last = !page.more || page.rows.is_empty();
            all.extend(page.rows);
            if is_last {
                break;
            }
        }
        all.sort_by_key(|row| (row.reference.site, row.reference.id));
        Ok(all)
    }

    /// The runs of a declaration that reports saw, at most `most` of them.
    pub fn observations(
        &self,
        target: SymbolId,
        most: usize,
    ) -> Result<Vec<Observation>, EngineError> {
        Ok(self.ask([])?.observations(target, most)?)
    }

    pub fn mentions(&self, name: &str, most: usize) -> Result<Page<RelativePath>, EngineError> {
        let used = Used::Name(name.to_owned());
        Ok(self.ask([used])?.mentions(name, most)?)
    }

    /// How many files may hold any name, since their words are not known here.
    pub fn wordless(&self) -> Result<usize, EngineError> {
        self.remembered([], &self.memory.wordless, (), |reader| {
            Ok(reader.wordless()?.len())
        })
    }

    /// What builds say of one reference.
    pub fn bindings(&self, row: &ReferenceRow) -> Result<Vec<Binding>, EngineError> {
        let used = Used::Bindings(row.file.path.clone());
        Ok(self.ask([used])?.bindings_from(row.id())?)
    }

    /// Whether what builds say of one reference is of another state of the code.
    pub fn moved(&self, row: &ReferenceRow) -> Result<Option<Moved>, EngineError> {
        Ok(self.ask([])?.moved(row.id())?)
    }

    /// The bindings to a declaration, of whatever files. Nothing says which files those are, so no
    /// resolution may rest on them.
    pub fn bindings_to(
        &self,
        target: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<Binding>, EngineError> {
        let reader = self.ask([])?;
        Ok(reader.bindings_to(target, after, most)?)
    }

    pub fn declaration_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Option<Arc<DeclarationRow>>, EngineError> {
        let used = Used::File(path.clone());
        let row = self.ask([used])?.declaration_at(path, offset)?;
        Ok(row.map(Arc::new))
    }

    pub fn reference_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Option<ReferenceRow>, EngineError> {
        let used = Used::File(path.clone());
        Ok(self.ask([used])?.reference_at(path, offset)?)
    }

    pub fn local_at(&self, path: &RelativePath, offset: u32) -> Result<Option<Local>, EngineError> {
        let used = Used::File(path.clone());
        Ok(self.ask([used])?.local_at(path, offset)?)
    }

    /// Why a module inside a file, or the file itself for no names, may declare more than is known of
    /// it; none when all of it was read and no macro stands there that may declare something.
    pub fn hides(&self, file: &SourceFile, inside: &[String]) -> Result<Option<Gap>, EngineError> {
        let hiding = self.hidden.or_else(file.id, || self.hiding_of(file))?;
        let stands_there = |of: &&(Vec<String>, Site)| of.0 == inside;
        let expanded = hiding.macros.iter().find(stands_there);
        let expanded = expanded.map(|(_, site)| macro_at(file, *site));
        Ok(hiding.of_file.clone().or(expanded))
    }

    fn hiding_of(&self, file: &SourceFile) -> Result<Arc<Hiding>, EngineError> {
        let used = Used::File(file.path.clone());
        let skeleton = self.skeleton(file)?;
        self.remembered([used], &self.memory.hidden, file.id, |reader| {
            let gaps = reader.gaps(GapScope::File(file.path.clone()), MOST_GAPS)?;
            Ok(Arc::new(hiding(file, gaps, skeleton.as_deref())))
        })
    }

    /// The first name outside every function of a file that only the running program knows.
    pub fn computed_name(&self, file: &SourceFile) -> Result<Option<Gap>, EngineError> {
        let hiding = self.hidden.or_else(file.id, || self.hiding_of(file))?;
        Ok(hiding.computed.clone())
    }

    /// A macro that stands directly in a type or in a block, and may give it members that nobody
    /// sees.
    pub fn macro_in(&self, holder: &DeclarationRow) -> Result<Option<Gap>, EngineError> {
        let Some(skeleton) = self.skeleton(&holder.file)? else {
            return Ok(None);
        };
        let own = Some(holder.declaration.id);
        let expanded = skeleton.macros.iter().find(|one| one.source == own);
        Ok(expanded.map(|one| macro_at(&holder.file, one.site)))
    }

    /// Whether a type gets members while the program runs.
    pub fn registers_members(&self, row: &DeclarationRow) -> Result<bool, EngineError> {
        let scope = GapScope::Declaration(row.id());
        let used = Used::File(row.file.path.clone());
        let gaps = self.ask([used])?.gaps(scope, MOST_GAPS)?;
        Ok(gaps
            .iter()
            .any(|gap| gap.reason == GapReason::DynamicRegistration))
    }

    /// What is not known inside a declaration.
    pub fn gaps_in(&self, row: &DeclarationRow) -> Result<Vec<Gap>, EngineError> {
        let scope = GapScope::Declaration(row.id());
        let used = Used::File(row.file.path.clone());
        Ok(self.ask([used])?.gaps(scope, MOST_GAPS)?)
    }

    /// Why declarations may be missing from a file, or from any file at all.
    pub fn hiding_gaps(&self, file: Option<&RelativePath>) -> Result<Vec<Gap>, EngineError> {
        let (scope, most) = match file {
            Some(path) => (GapScope::File(path.clone()), MOST_GAPS),
            None => (GapScope::Everything, MOST_GAPS_OF_ALL),
        };
        let mut gaps = self.ask([])?.gaps(scope, most)?;
        let is_cut = gaps.len() >= most;
        gaps.retain(|gap| hides(&gap.reason));
        gaps.sort();
        if is_cut {
            gaps.push(Gap {
                path: file.cloned(),
                detail: Some(format!("only {most} of what is not known were looked at")),
                ..Gap::new(GapReason::TooManyFacts)
            });
        }
        Ok(gaps)
    }
}

fn shared(rows: Vec<DeclarationRow>) -> Arc<[Arc<DeclarationRow>]> {
    rows.into_iter().map(Arc::new).collect()
}

fn macro_at(file: &SourceFile, site: Site) -> Gap {
    Gap {
        path: Some(file.path.clone()),
        site: Some(site),
        ..Gap::new(GapReason::MacroCall)
    }
}

/// Why a file with these gaps may declare more than is known of it.
fn hiding(file: &SourceFile, gaps: Vec<Gap>, skeleton: Option<&Skeleton>) -> Hiding {
    // One of these may stand behind the gaps that were looked at.
    let cut = (gaps.len() >= MOST_GAPS).then(|| Gap {
        path: Some(file.path.clone()),
        ..Gap::new(GapReason::TooManyFacts)
    });
    let mut macros = Vec::new();
    let mut computed = None;
    if let Some(skeleton) = skeleton {
        let is_computed = |gap: &&Gap| {
            gap.reason == GapReason::DynamicName
                && !gap.site.is_some_and(|site| is_in_function(skeleton, site))
        };
        computed = gaps.iter().find(is_computed).cloned();
        for one in &skeleton.macros {
            let holder = one.source.and_then(|id| skeleton.declaration(id));
            if holder.is_none_or(|holder| holder.kind == DeclarationKind::Module) {
                macros.push((modules_around(skeleton, one.site.span), one.site));
            }
        }
    }
    Hiding {
        of_file: gaps.into_iter().find(|gap| hides(&gap.reason)).or(cut),
        macros,
        computed,
    }
}

/// Whether a place runs only when a function of the file is called.
fn is_in_function(skeleton: &Skeleton, site: Site) -> bool {
    let mut declarations = skeleton.declarations.iter();
    declarations.any(|one| one.kind.is_function() && one.extent.holds(site.span))
}

/// Whether a file with such a gap may declare more than is known of it.
const fn hides(reason: &GapReason) -> bool {
    matches!(
        reason,
        GapReason::GrammarError
            | GapReason::AdapterFailed
            | GapReason::UnknownLanguage
            | GapReason::FileTooLarge
            | GapReason::TooManyFacts
    )
}

/// The modules that a file declares and other files of the tree hold.
fn children_of(skeleton: &Skeleton) -> BTreeSet<FileModule> {
    let children = skeleton.children.iter();
    let modules = children.filter_map(|child| match &child.module {
        ModuleRef::Tree(path) => Some(FileModule::Tree(path.clone())),
        ModuleRef::Named(_)
        | ModuleRef::Root(_)
        | ModuleRef::Absolute(_)
        | ModuleRef::Package { .. } => None,
    });
    modules.collect()
}
