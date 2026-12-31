//! The files in which something may stand now that a change took away from where it was.
//!
//! A block or a macro can give a type its members from any file, and no name of a use leads there. So
//! each file that is new or may have another text counts, wherever it stands, unless it was read through
//! or cannot hold code of a language that shares modules with that of the target. A file that is as it
//! was holds nothing that it did not hold before.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::facts::NamePath;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::reader::{DeclarationRow, GraphReader, SourceFile};

use super::segments;
use super::unread::ending;
use crate::delta::{Delta, unread_files};
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::hidden::{is_unread, unread, unread_file};
use crate::lookups::go_on;
use crate::modules::{ITSELF, share_modules};
use crate::view::View;

/// The endings of formats that hold no code: no loader of a language that is read takes such a file for
/// code, so that no definition can have gone there, whatever names stand in it.
const WITHOUT_CODE: [&str; 20] = [
    "md", "markdown", "rst", "adoc", "txt", "csv", "tsv", "json", "yaml", "yml", "toml", "lock",
    "xml", "svg", "sql", "css", "scss", "less", "po", "pot",
];

/// What a use led to and is not found any more.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Lost {
    language: Language,
    /// The names that it may have.
    names: BTreeSet<String>,
    /// The names of the type that holds it.
    holders: BTreeSet<String>,
}

impl Lost {
    pub fn of(target: &DeclarationRow, holders: Vec<String>) -> Self {
        Self {
            language: target.file.language.clone(),
            names: [target.declaration.name.clone()].into(),
            holders: holders.into_iter().collect(),
        }
    }

    /// What a name in a file led to. A whole module is called by the last part of its path.
    pub fn by_path(path: &NamePath, by: &SourceFile) -> Self {
        let names = path.candidates.iter().filter_map(|candidate| {
            let mut segments = segments(&candidate.module, &candidate.name);
            segments.retain(|segment| segment != ITSELF);
            segments.pop()
        });
        Self {
            language: by.language.clone(),
            names: names.collect(),
            holders: BTreeSet::new(),
        }
    }
}

/// What the new state has at a path where it may have another text than the old one.
enum Changed {
    /// A file that was not read, or a directory that may not be opened, with the reason.
    Unread(RelativePath, Gap),
    Read {
        file: Arc<SourceFile>,
        /// Why the file may hold more than is known of it.
        hides: Option<Gap>,
        /// The first macro that is called in it outside every function.
        expanded: Option<Gap>,
    },
}

/// What changed between two states, as far as it may hide something.
pub(crate) struct ChangedFiles<'u, 'v, R: GraphReader + ?Sized> {
    before: &'u View<'v, R>,
    after: &'u View<'v, R>,
    delta: &'u Delta,
    all: OnceCell<Vec<Changed>>,
    /// The languages of the files that the two states read, by the endings of their names.
    languages: OnceCell<BTreeMap<String, BTreeSet<Language>>>,
    /// What was found for each thing that was asked for.
    known: RefCell<BTreeMap<Lost, Vec<Gap>>>,
}

impl<'u, 'v, R: GraphReader + ?Sized> ChangedFiles<'u, 'v, R> {
    pub const fn between(
        (before, after): (&'u View<'v, R>, &'u View<'v, R>),
        delta: &'u Delta,
    ) -> Self {
        Self {
            before,
            after,
            delta,
            all: OnceCell::new(),
            languages: OnceCell::new(),
            known: RefCell::new(BTreeMap::new()),
        }
    }

    /// The files, the directories and the macros that may hold what is lost, though it was not seen
    /// there.
    pub fn may_hold(&self, lost: &Lost) -> Result<Vec<Gap>, EngineError> {
        if let Some(known) = self.known.borrow().get(lost) {
            return Ok(known.clone());
        }
        let lookups = &self.after.engine.question().lookups;
        let named = self.naming(&lost.names)?;
        let holder_named = self.naming(&lost.holders)?;
        let wordless = self.after.engine.reader().wordless()?;
        let mut gaps = Vec::new();
        for one in self.all()? {
            let (file, hides, expanded) = match one {
                Changed::Unread(path, gap) => {
                    let is_directory = self.delta.closed.contains(path);
                    if is_directory || self.may_be_code(path, &lost.language)? {
                        gaps.push(gap.clone());
                    }
                    continue;
                }
                Changed::Read {
                    file,
                    hides,
                    expanded,
                } => (file, hides, expanded),
            };
            let name = named.get(&file.path);
            if is_unread(file) {
                let may_have_it = name.is_some() || wordless.contains(&file.path);
                if !may_have_it || !self.may_be_code(&file.path, &lost.language)? {
                    continue;
                }
                gaps.push(match name {
                    Some(name) => unread(lookups, name, file.path.clone())?,
                    None => unread_file(lookups, file.path.clone())?,
                });
            } else if share_modules(&file.language, &lost.language) {
                gaps.extend(hides.clone());
                // What a macro is given is known only as words of the whole file.
                let is_given = name.is_some() || holder_named.contains_key(&file.path);
                gaps.extend(expanded.clone().filter(|_| is_given));
            }
        }
        self.known.borrow_mut().insert(lost.clone(), gaps.clone());
        Ok(gaps)
    }

    /// Whether a file that nobody read as code may hold some that shares modules with a language. Only the
    /// ending of its name can tell that it does not.
    fn may_be_code(&self, path: &RelativePath, shared: &Language) -> Result<bool, EngineError> {
        let Some(ending) = ending(path).map(str::to_ascii_lowercase) else {
            return Ok(true);
        };
        if WITHOUT_CODE.contains(&ending.as_str()) {
            return Ok(false);
        }
        let known = self.languages()?.get(&ending);
        Ok(known.is_none_or(|known| known.iter().any(|one| share_modules(one, shared))))
    }

    fn languages(&self) -> Result<&BTreeMap<String, BTreeSet<Language>>, EngineError> {
        if let Some(known) = self.languages.get() {
            return Ok(known);
        }
        let mut languages: BTreeMap<String, BTreeSet<Language>> = BTreeMap::new();
        for state in [self.before, self.after] {
            for row in state.engine.question().lookups.files()? {
                // That nothing reads a file as code does not say that it holds none.
                if let Some(ending) = ending(&row.file.path).filter(|_| !is_unread(&row.file)) {
                    let known = languages.entry(ending.to_ascii_lowercase()).or_default();
                    known.insert(row.file.language.clone());
                }
            }
        }
        Ok(self.languages.get_or_init(|| languages))
    }

    /// The files that have one of these names where no reference covers it, each with the name.
    fn naming<'n>(
        &self,
        names: &'n BTreeSet<String>,
    ) -> Result<BTreeMap<RelativePath, &'n str>, EngineError> {
        let lookups = &self.after.engine.question().lookups;
        let mut files = BTreeMap::new();
        for name in names {
            let page = lookups.mentions(name, usize::MAX)?;
            files.extend(page.rows.into_iter().map(|path| (path, name.as_str())));
        }
        Ok(files)
    }

    fn all(&self) -> Result<&[Changed], EngineError> {
        if let Some(known) = self.all.get() {
            return Ok(known);
        }
        let unread_before = unread_files(self.before.engine.reader())?;
        let mut all = Vec::new();
        for (path, gap) in unread_files(self.after.engine.reader())? {
            if !unread_before.contains_key(&path) || self.delta.unread.contains(&path) {
                all.push(Changed::Unread(path, gap));
            }
        }
        let changed = self.delta.files.iter();
        let changed = changed.filter_map(|file| file.after.as_ref());
        // Of a file that was not read before nobody knows whether it has the same text now.
        let changed: BTreeSet<&RelativePath> = changed.chain(unread_before.keys()).collect();
        let lookups = &self.after.engine.question().lookups;
        for path in changed {
            go_on(self.after.engine.budget())?;
            let Some(row) = lookups.file(path)? else {
                continue;
            };
            let skeleton = lookups.skeleton(&row.file)?;
            let mut macros = skeleton.iter().flat_map(|skeleton| &skeleton.macros);
            let expanded = macros.next().map(|one| {
                let at = Spot {
                    file: Arc::clone(&row.file),
                    site: one.site,
                };
                at.gap(GapReason::MacroCall, None)
            });
            all.push(Changed::Read {
                file: Arc::clone(&row.file),
                hides: lookups.hiding_gaps(Some(path))?.into_iter().next(),
                expanded,
            });
        }
        Ok(self.all.get_or_init(|| all))
    }
}
