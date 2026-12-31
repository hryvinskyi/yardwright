//! A graph in memory.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use super::index::{Index, position, under};
use crate::adapter::AdapterProgram;
use crate::digest::{Digest, EncodeError};
use crate::facts::{
    Condition, Declaration, FileFacts, FileModule, Import, Local, LocalId, ModuleRef, Skeleton,
};
use crate::gaps::{Gap, GapReason};
use crate::interfaces::InterfaceFact;
use crate::names::{RelativePath, RepositoryId, Sought, sought, words_in};
use crate::packages::Package;
use crate::reader::{
    Binding, BindingTarget, Coverage, DeclarationRow, FileId, FileRow, GapScope, GraphReader,
    ImportRow, Moved, Observation, Page, Programs, ReadError, ReferenceId, ReferenceRow,
    Resolution, SourceFile, SymbolId,
};
use crate::snapshot::{Layer, Revision, Version};

/// A whole graph over the facts of some files. It answers as a kept one has to. Its files have their
/// ids in the order of their paths.
#[derive(Debug)]
pub struct MemoryGraph {
    version: Version,
    files: Vec<MemoryFile>,
    index: Index,
    packages: Arc<[Package]>,
    interfaces: Arc<[InterfaceFact]>,
    bindings: Vec<Binding>,
    covered: BTreeSet<RelativePath>,
    observations: Vec<Observation>,
    gaps: Vec<Gap>,
    kept: Mutex<BTreeMap<ReferenceId, Resolution>>,
}

#[derive(Debug)]
struct MemoryFile {
    row: FileRow,
    facts: Arc<FileFacts>,
}

impl MemoryGraph {
    /// The graph of these files. The digest of a file's bytes is that of its facts until
    /// [`MemoryGraph::with_content`] says another.
    ///
    /// # Errors
    /// [`EncodeError`] when facts cannot be written as JSON.
    pub fn of(files: Vec<(RelativePath, FileFacts)>) -> Result<Self, EncodeError> {
        let sorted: BTreeMap<RelativePath, FileFacts> = files.into_iter().collect();
        let modules = Modules::of(sorted.values());
        let files = (0..)
            .zip(sorted)
            .map(|(id, (path, facts))| {
                let digest = facts.canonical()?.digest();
                let file = SourceFile {
                    id: FileId(id),
                    path,
                    content: digest,
                    language: facts.language.clone(),
                    module: facts.module.clone(),
                    conditions: modules.conditions(&facts.module),
                };
                let row = FileRow {
                    file: Arc::new(file),
                    facts: digest,
                    lines: facts.lines.clone(),
                };
                Ok(MemoryFile {
                    row,
                    facts: Arc::new(facts),
                })
            })
            .collect::<Result<Vec<_>, EncodeError>>()?;
        let snapshot = files.iter().fold(String::new(), |all, file| {
            format!("{all}{} {}\n", file.row.file.path, file.row.facts)
        });
        let mut index = Index::default();
        for file in &files {
            index.add(file.row.file.id, &file.row.file.path, &file.facts);
        }
        Ok(Self {
            index,
            version: Version {
                repository: RepositoryId::made_up(),
                revision: Revision::zero(),
                layer: Layer::Revision,
                snapshot: Digest::of(snapshot.as_bytes()),
                built_at: None,
            },
            files,
            packages: Arc::new([]),
            interfaces: Arc::new([]),
            bindings: Vec::new(),
            covered: BTreeSet::new(),
            observations: Vec::new(),
            gaps: Vec::new(),
            kept: Mutex::default(),
        })
    }

    /// The same graph of another state of the code.
    #[must_use]
    pub fn with_version(mut self, version: Version) -> Self {
        self.version = version;
        self
    }

    /// The same graph with the digest of a file's bytes, if it has the file.
    #[must_use]
    pub fn with_content(mut self, path: &RelativePath, content: Digest) -> Self {
        for file in &mut self.files {
            if file.row.file.path == *path {
                file.row.file = Arc::new(SourceFile {
                    content,
                    ..SourceFile::clone(&file.row.file)
                });
            }
        }
        self
    }

    /// The same graph with these packages.
    #[must_use]
    pub fn with_packages(mut self, packages: Vec<Package>) -> Self {
        self.packages = packages.into();
        self
    }

    /// The same graph with what documents say of interfaces.
    #[must_use]
    pub fn with_interfaces(mut self, interfaces: Vec<InterfaceFact>) -> Self {
        self.interfaces = interfaces.into();
        self
    }

    /// The same graph with these bindings, of builds that saw the facts of the `covered` files. A
    /// build may cover a file for which it names no target.
    #[must_use]
    pub fn with_bindings(
        mut self,
        mut bindings: Vec<Binding>,
        covered: impl IntoIterator<Item = RelativePath>,
    ) -> Self {
        bindings.sort_by(|one, other| {
            (one.reference, &one.source, &one.target).cmp(&(
                other.reference,
                &other.source,
                &other.target,
            ))
        });
        self.bindings = bindings;
        self.covered = covered.into_iter().collect();
        self
    }

    /// The same graph with these observations.
    #[must_use]
    pub fn with_observations(mut self, observations: Vec<Observation>) -> Self {
        self.observations = observations;
        self
    }

    /// The same graph with gaps that the facts of no file state.
    #[must_use]
    pub fn with_gaps(mut self, gaps: Vec<Gap>) -> Self {
        self.gaps = gaps;
        self
    }

    fn at(&self, path: &RelativePath) -> Option<&MemoryFile> {
        self.by_id(*self.index.paths.get(path)?)
    }

    fn by_id(&self, id: FileId) -> Option<&MemoryFile> {
        self.files.get(usize::try_from(id.0).ok()?)
    }

    /// The declarations of all files that fit. A row is made of those only, which keeps a graph fast
    /// that is asked many questions.
    fn all_declarations(
        &self,
        fits: impl Fn(&Declaration) -> bool + Copy,
    ) -> impl Iterator<Item = DeclarationRow> {
        self.files
            .iter()
            .flat_map(move |file| file.declarations(fits))
    }

    fn symbol(&self, id: SymbolId) -> Option<DeclarationRow> {
        self.by_id(id.file)?.declaration(id.local)
    }

    /// The references with these ids that stand behind another one.
    fn references_behind(
        &self,
        ids: impl Iterator<Item = ReferenceId>,
        after: Option<ReferenceId>,
    ) -> impl Iterator<Item = ReferenceRow> {
        ids.filter(move |id| Some(*id) > after)
            .filter_map(|id| self.by_id(id.file)?.reference(id.local))
    }

    fn all_imports(&self) -> impl Iterator<Item = ImportRow> {
        self.files.iter().flat_map(MemoryFile::imports)
    }

    /// The gaps of some files, and those that the facts of no file state.
    fn gaps_of<'g>(
        &'g self,
        files: impl Iterator<Item = &'g MemoryFile>,
    ) -> impl Iterator<Item = Gap> {
        files
            .flat_map(MemoryFile::gaps)
            .chain(self.gaps.iter().cloned())
    }
}

impl MemoryFile {
    fn declarations(
        &self,
        fits: impl Fn(&Declaration) -> bool,
    ) -> impl Iterator<Item = DeclarationRow> {
        self.facts
            .declarations
            .iter()
            .filter(move |declaration| fits(declaration))
            .filter_map(|declaration| self.declaration(declaration.id))
    }

    fn declaration(&self, id: LocalId) -> Option<DeclarationRow> {
        Some(DeclarationRow {
            file: Arc::clone(&self.row.file),
            qualified: self.facts.qualified(id)?,
            declaration: self.facts.declaration(id)?.clone(),
        })
    }

    fn reference(&self, id: LocalId) -> Option<ReferenceRow> {
        let reference = self.facts.references.get(position(id)?)?;
        Some(ReferenceRow {
            file: Arc::clone(&self.row.file),
            reference: reference.clone(),
        })
    }

    fn import(&self, position: usize) -> Option<ImportRow> {
        let import = self.facts.imports.get(position)?;
        Some(ImportRow {
            file: Arc::clone(&self.row.file),
            import: import.clone(),
        })
    }

    fn imports(&self) -> impl Iterator<Item = ImportRow> {
        (0..self.facts.imports.len()).filter_map(|position| self.import(position))
    }

    fn gaps(&self) -> impl Iterator<Item = Gap> {
        self.facts.gaps.iter().map(|gap| Gap {
            path: Some(self.row.file.path.clone()),
            ..gap.clone()
        })
    }

    /// Whether the grammar read the whole file.
    fn is_read_whole(&self) -> bool {
        self.facts
            .gaps
            .iter()
            .all(|gap| gap.reason != GapReason::GrammarError)
    }
}

/// Which files' modules other files declare, and under which conditions.
struct Modules(BTreeMap<Vec<String>, Vec<(FileModule, Vec<Condition>)>>);

impl Modules {
    fn of<'a>(files: impl Iterator<Item = &'a FileFacts>) -> Self {
        let mut parents: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for facts in files {
            for child in &facts.children {
                if let ModuleRef::Tree(segments) = &child.module {
                    parents
                        .entry(segments.clone())
                        .or_default()
                        .push((facts.module.clone(), child.conditions.clone()));
                }
            }
        }
        Self(parents)
    }

    /// Every condition on the way up from a module. A module that two files declare stands under
    /// the conditions of both.
    fn conditions(&self, module: &FileModule) -> Vec<Condition> {
        let mut found = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut waiting = vec![module.clone()];
        while let Some(module) = waiting.pop() {
            let FileModule::Tree(segments) = &module else {
                continue;
            };
            for (parent, conditions) in self.0.get(segments).into_iter().flatten() {
                found.extend(conditions.iter().cloned());
                if seen.insert(parent.clone()) {
                    waiting.push(parent.clone());
                }
            }
        }
        found.into_iter().collect()
    }
}

/// The words of a name and the name itself, all in lower case.
fn words_of(name: &str) -> BTreeSet<String> {
    let words = words_in(name).into_iter().chain([name.to_owned()]);
    words.map(|word| word.to_lowercase()).collect()
}

impl GraphReader for MemoryGraph {
    fn version(&self) -> &Version {
        &self.version
    }

    fn programs(&self) -> Result<Arc<Programs>, ReadError> {
        let of = |file: &MemoryFile| {
            let program = AdapterProgram::of(&file.facts.grammar)?;
            Some((file.facts.language.clone(), program))
        };
        Ok(Arc::new(self.files.iter().filter_map(of).collect()))
    }

    fn coverage(&self) -> Result<Coverage, ReadError> {
        let mut coverage = Coverage::default();
        for file in &self.files {
            let language = coverage
                .languages
                .entry(file.facts.language.clone())
                .or_default();
            if self.covered.contains(&file.row.file.path) {
                language.semantic += 1;
            } else if file.is_read_whole() {
                language.declared += 1;
            } else {
                language.syntax += 1;
            }
        }
        Ok(coverage)
    }

    fn packages(&self) -> Result<Arc<[Package]>, ReadError> {
        Ok(Arc::clone(&self.packages))
    }

    fn interfaces(&self) -> Result<Arc<[InterfaceFact]>, ReadError> {
        Ok(Arc::clone(&self.interfaces))
    }

    fn file(&self, path: &RelativePath) -> Result<Option<FileRow>, ReadError> {
        Ok(self.at(path).map(|file| file.row.clone()))
    }

    fn facts(&self, file: FileId) -> Result<Option<Arc<FileFacts>>, ReadError> {
        Ok(self.by_id(file).map(|file| Arc::clone(&file.facts)))
    }

    fn skeleton(&self, file: FileId) -> Result<Option<Arc<Skeleton>>, ReadError> {
        let file = self.by_id(file);
        Ok(file.map(|file| Arc::new(Skeleton::of(&file.facts))))
    }

    fn files(&self, after: Option<&RelativePath>, most: usize) -> Result<Page<FileRow>, ReadError> {
        let rows = self
            .files
            .iter()
            .map(|file| &file.row)
            .filter(|row| after.is_none_or(|after| row.file.path > *after));
        Ok(Page::first(rows.cloned(), most))
    }

    fn files_of(&self, module: &FileModule) -> Result<Vec<FileRow>, ReadError> {
        Ok(under(&self.index.modules, module)
            .filter_map(|id| self.by_id(id))
            .map(|file| file.row.clone())
            .collect())
    }

    fn declarations_named(
        &self,
        name: &str,
        most: usize,
    ) -> Result<Page<DeclarationRow>, ReadError> {
        let rows = under(&self.index.declarations, name).filter_map(|id| self.symbol(id));
        Ok(Page::first(rows, most))
    }

    fn declarations_starting(
        &self,
        prefix: &str,
        most: usize,
    ) -> Result<Page<DeclarationRow>, ReadError> {
        let rows = self.all_declarations(|declaration| declaration.name.starts_with(prefix));
        Ok(Page::first(rows, most))
    }

    fn declaration(&self, id: SymbolId) -> Result<Option<DeclarationRow>, ReadError> {
        Ok(self.symbol(id))
    }

    fn declaration_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Option<DeclarationRow>, ReadError> {
        Ok(self.at(path).and_then(|file| {
            file.declarations(|declaration| declaration.site.span.contains(offset))
                .next()
        }))
    }

    fn members(&self, container: SymbolId) -> Result<Vec<DeclarationRow>, ReadError> {
        Ok(self
            .by_id(container.file)
            .into_iter()
            .flat_map(|file| {
                file.declarations(|declaration| declaration.container == Some(container.local))
            })
            .collect())
    }

    fn implementations_of(&self, type_or_contract: &str) -> Result<Vec<DeclarationRow>, ReadError> {
        Ok(under(&self.index.blocks, type_or_contract)
            .filter_map(|id| self.symbol(id))
            .collect())
    }

    fn subtypes_of(&self, name: &str) -> Result<Vec<DeclarationRow>, ReadError> {
        Ok(under(&self.index.subtypes, name)
            .filter_map(|id| self.symbol(id))
            .collect())
    }

    fn imports(&self, file: FileId) -> Result<Arc<[Import]>, ReadError> {
        Ok(self
            .by_id(file)
            .map(|file| file.facts.imports.clone())
            .unwrap_or_default()
            .into())
    }

    fn imports_from(&self, first: &str, most: usize) -> Result<Page<ImportRow>, ReadError> {
        let mut rows: Vec<ImportRow> = self
            .all_imports()
            .filter(|row| row.import.path.beginnings().any(|own| own == first))
            .collect();
        rows.sort_by_key(|row| (row.file.id, row.import.site.span.start));
        Ok(Page::first(rows, most))
    }

    fn reference(&self, id: ReferenceId) -> Result<Option<ReferenceRow>, ReadError> {
        Ok(self
            .by_id(id.file)
            .and_then(|file| file.reference(id.local)))
    }

    fn references_named(
        &self,
        name: &str,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<ReferenceRow>, ReadError> {
        let ids = under(&self.index.references, name);
        Ok(Page::first(self.references_behind(ids, after), most))
    }

    fn references_from(
        &self,
        source: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<ReferenceRow>, ReadError> {
        let ids = under(&self.index.sources, &source);
        Ok(Page::first(self.references_behind(ids, after), most))
    }

    fn reference_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Option<ReferenceRow>, ReadError> {
        Ok(self.at(path).and_then(|file| {
            let mut references = file.facts.references.iter();
            let there = references.find(|one| one.site.span.contains(offset))?;
            file.reference(there.id)
        }))
    }

    fn local_at(&self, path: &RelativePath, offset: u32) -> Result<Option<Local>, ReadError> {
        Ok(self.at(path).and_then(|file| {
            file.facts
                .locals
                .iter()
                .find(|local| local.site.span.contains(offset))
                .cloned()
        }))
    }

    fn aliases_of(&self, name: &str) -> Result<Vec<ImportRow>, ReadError> {
        Ok(under(&self.index.aliases, name)
            .filter_map(|(file, position)| self.by_id(file)?.import(position))
            .collect())
    }

    fn bindings_from(&self, reference: ReferenceId) -> Result<Vec<Binding>, ReadError> {
        Ok(self
            .bindings
            .iter()
            .filter(|binding| binding.reference == reference)
            .cloned()
            .collect())
    }

    fn moved(&self, _: ReferenceId) -> Result<Option<Moved>, ReadError> {
        Ok(None)
    }

    fn bindings_to(
        &self,
        target: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<Binding>, ReadError> {
        let mut rows: Vec<Binding> = self
            .bindings
            .iter()
            .filter(|binding| {
                binding.target == BindingTarget::Here(target) && Some(binding.reference) > after
            })
            .cloned()
            .collect();
        // The page goes on to the end of the bindings of its last reference.
        let end = match most.checked_sub(1).map(|last| rows.get(last)) {
            None => 0,
            Some(None) => rows.len(),
            Some(Some(last)) => {
                let last = last.reference;
                rows.partition_point(|binding| binding.reference <= last)
            }
        };
        let more = end < rows.len();
        rows.truncate(end);
        Ok(Page { rows, more })
    }

    fn gaps(&self, scope: GapScope, most: usize) -> Result<Vec<Gap>, ReadError> {
        let extent = match &scope {
            GapScope::Declaration(id) => self.declaration(*id)?,
            GapScope::Everything
            | GapScope::Listed
            | GapScope::Directory(_)
            | GapScope::File(_) => None,
        };
        let holds = |gap: &Gap| match &scope {
            GapScope::Everything | GapScope::Listed => true,
            GapScope::Directory(directory) => {
                gap.path.as_ref().is_some_and(|path| directory.holds(path))
            }
            GapScope::File(path) => gap.path.as_ref() == Some(path),
            GapScope::Declaration(_) => extent.as_ref().is_some_and(|row| {
                gap.path.as_ref() == Some(&row.file.path)
                    && gap
                        .site
                        .is_some_and(|site| row.declaration.extent.holds(site.span))
            }),
        };
        let only = match &scope {
            GapScope::Everything | GapScope::Directory(_) => None,
            GapScope::Listed => Some(None),
            GapScope::File(path) => Some(self.at(path)),
            GapScope::Declaration(id) => Some(self.by_id(id.file)),
        };
        Ok(match only {
            Some(file) => self
                .gaps_of(file.into_iter())
                .filter(holds)
                .take(most)
                .collect(),
            None => self
                .gaps_of(self.files.iter())
                .filter(holds)
                .take(most)
                .collect(),
        })
    }

    fn mentions(&self, name: &str, most: usize) -> Result<Page<RelativePath>, ReadError> {
        let rows = self
            .files
            .iter()
            .filter(|file| file.facts.words.iter().any(|word| word == name))
            .map(|file| file.row.file.path.clone());
        Ok(Page::first(rows, most))
    }

    fn wordless(&self) -> Result<Vec<RelativePath>, ReadError> {
        let lacking = self.files.iter().filter(|file| file.facts.lacks_words());
        Ok(lacking.map(|file| file.row.file.path.clone()).collect())
    }

    fn search(
        &self,
        words: &[String],
        most: usize,
    ) -> Result<Vec<(DeclarationRow, f64)>, ReadError> {
        let words: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
        let mut found: Vec<(DeclarationRow, u32)> = self
            .all_declarations(|_| true)
            .filter_map(|row| {
                let own = words_of(&row.qualified);
                let hits = (0..)
                    .zip(words.iter().filter(|word| match sought(word) {
                        Sought::Beginning(stem) => own.iter().any(|one| one.starts_with(stem)),
                        Sought::Whole(word) => own.contains(word),
                    }))
                    .map(|(before, _)| before + 1)
                    .last()?;
                Some((row, hits))
            })
            .collect();
        // Rows of one weight stay in the order of their ids.
        found.sort_by_key(|(_, hits)| std::cmp::Reverse(*hits));
        found.truncate(most);
        Ok(found
            .into_iter()
            .map(|(row, hits)| (row, f64::from(hits)))
            .collect())
    }

    fn observations(&self, target: SymbolId, most: usize) -> Result<Vec<Observation>, ReadError> {
        let of_target = |observation: &&Observation| observation.target == target;
        let mut runs: Vec<Observation> = self
            .observations
            .iter()
            .filter(of_target)
            .cloned()
            .collect();
        // Those of one report stay in the order in which it gives them.
        runs.sort_by_key(|observation| observation.report);
        runs.truncate(most);
        Ok(runs)
    }

    fn resolved(&self, reference: ReferenceId) -> Result<Option<Resolution>, ReadError> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(kept.get(&reference).cloned())
    }

    fn keep(&self, resolution: &Resolution) -> Result<(), ReadError> {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.insert(resolution.reference, resolution.clone());
        Ok(())
    }
}
