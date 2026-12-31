//! The files in which something may stand now that a change took away from where it was.
//!
//! A block or a macro can give a type its members from any file, and no name of a use leads there. So
//! each file that is new or may have another text counts, wherever it stands, unless it was read through
//! or cannot hold code of a language that shares modules with that of the target. Of the files that are
//! as they were only those count that call a macro which a changed file declares: the same call can stand
//! for something else now.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::facts::{
    Declaration, DeclarationKind, LocalId, NamePath, Reference, ReferenceRole, Target,
};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::reader::{DeclarationRow, GraphReader, ReferenceRow, SourceFile, SymbolId};
use yw_code_model::terms::{Term, TermKind};

use super::segments;
use super::unread::ending;
use crate::delta::{Delta, unread_files};
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::hidden::{is_unread, unread, unread_file};
use crate::lookups::go_on;
use crate::modules::{ITSELF, offers_by_code, share_modules};
use crate::view::View;
use crate::wanted::Wanted;

/// The endings of formats that hold no code: no loader of a language that is read takes such a file for
/// code, so that no definition can have gone there, whatever names stand in it.
const WITHOUT_CODE: [&str; 20] = [
    "md", "markdown", "rst", "adoc", "txt", "csv", "tsv", "json", "yaml", "yml", "toml", "lock",
    "xml", "svg", "sql", "css", "scss", "less", "po", "pot",
];

/// The member of a class in JavaScript that holds what its values have.
const PROTOTYPE: &str = "prototype";

/// What a use led to and is not found any more.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Lost {
    pub language: Language,
    /// The names that it may have.
    names: BTreeSet<String>,
    /// The type that holds it.
    pub holder: Holder,
}

/// A type that has a member no longer. It has no name when what is lost is no member.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Holder {
    /// The names that it was declared under, before the change and after it.
    pub names: BTreeSet<String>,
    /// The one that it is in the new state.
    pub now: Option<SymbolId>,
    /// The contract that the block fulfils in which the member stood.
    pub contract: Option<NamePath>,
}

impl Lost {
    pub fn of(target: &DeclarationRow, holder: Holder) -> Self {
        Self {
            language: target.file.language.clone(),
            names: [target.declaration.name.clone()].into(),
            holder,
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
            holder: Holder::default(),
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
    /// A file that is as it was, with the first call outside every function of a macro that may stand for
    /// something else now.
    Expanding(Arc<SourceFile>, Gap),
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
    /// The type aliases of the new state, by the name of what they may stand for.
    aliases: RefCell<BTreeMap<String, Vec<String>>>,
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
            aliases: RefCell::new(BTreeMap::new()),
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
        let holders = self.names_of(&lost.holder)?;
        let holder_named = self.naming(&holders)?;
        // What a macro is given is known only as words of the whole file.
        let is_given =
            |path: &RelativePath| named.contains_key(path) || holder_named.contains_key(path);
        let wordless = self.after.engine.reader().wordless()?;
        let mut gaps = Vec::new();
        for one in self.all()? {
            let (file, hides, expanded) = match one {
                Changed::Unread(path, gap) => {
                    if self.may_hide_code(path, &lost.language)? {
                        gaps.push(gap.clone());
                    }
                    continue;
                }
                Changed::Read {
                    file,
                    hides,
                    expanded,
                } => (file, hides, expanded),
                Changed::Expanding(file, gap) => {
                    if share_modules(&file.language, &lost.language) && is_given(&file.path) {
                        gaps.push(gap.clone());
                    }
                    continue;
                }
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
                gaps.extend(expanded.clone().filter(|_| is_given(&file.path)));
                gaps.extend(self.given_from_outside(file, lost, &holders)?);
            }
        }
        self.known.borrow_mut().insert(lost.clone(), gaps.clone());
        Ok(gaps)
    }

    /// The files that may have another text than before and were read.
    pub fn read(&self) -> Result<impl Iterator<Item = &Arc<SourceFile>>, EngineError> {
        Ok(self.all()?.iter().filter_map(|one| match one {
            Changed::Read { file, .. } => Some(file),
            Changed::Unread(..) | Changed::Expanding(..) => None,
        }))
    }

    /// The names by which a file that counts here may call a type: its own, those that an import gives it
    /// there or passes on, and those of its type aliases, wherever these are declared.
    pub fn names_of(&self, holder: &Holder) -> Result<BTreeSet<String>, EngineError> {
        let lookups = &self.after.engine.question().lookups;
        let counting = self.all()?.iter().filter_map(|one| match one {
            Changed::Read { file, .. } | Changed::Expanding(file, _) => Some(&file.path),
            Changed::Unread(..) => None,
        });
        let counting: BTreeSet<&RelativePath> = counting.collect();
        let mut names = BTreeSet::new();
        let mut waiting: Vec<String> = holder.names.iter().cloned().collect();
        while let Some(name) = waiting.pop() {
            go_on(self.after.engine.budget())?;
            for row in lookups.aliases(&name)?.iter() {
                let import = &row.import;
                let alias = import.name.as_ref().filter(|own| !names.contains(*own));
                if import.exported || counting.contains(&row.file.path) {
                    waiting.extend(alias.cloned());
                }
            }
            let aliases = self.aliases_of(&name)?.into_iter();
            waiting.extend(aliases.filter(|alias| !names.contains(alias)));
            names.insert(name);
        }
        Ok(names)
    }

    /// The names of the type aliases that may stand for what has this name. The file of an alias may call
    /// it by a name that no other file sees.
    fn aliases_of(&self, name: &str) -> Result<Vec<String>, EngineError> {
        if let Some(known) = self.aliases.borrow().get(name) {
            return Ok(known.clone());
        }
        let all = self.after.engine.question();
        let imports = all.lookups.aliases(name)?;
        let written = imports.iter().filter_map(|row| row.import.name.as_deref());
        let written: BTreeSet<&str> = written.chain([name]).collect();
        let is_of_a_type = |row: &ReferenceRow| row.reference.role == ReferenceRole::Type;
        let mut aliases = BTreeSet::new();
        for written in written {
            for row in all.naming(written, is_of_a_type)? {
                let alias = alias_of(&row.declaration);
                let Some((_, alias)) = alias.filter(|(of, _)| of.may_lead_to(name)) else {
                    continue;
                };
                if !self.is_of_a_block(&row)? {
                    aliases.insert(alias.clone());
                }
            }
        }
        let aliases: Vec<String> = aliases.into_iter().collect();
        let mut known = self.aliases.borrow_mut();
        known.insert(name.to_owned(), aliases.clone());
        Ok(aliases)
    }

    /// Whether something stands in a block, which gives what a contract asks for by that name. Nobody
    /// calls it so without the type of the block.
    fn is_of_a_block(&self, row: &DeclarationRow) -> Result<bool, EngineError> {
        let Some(local) = row.declaration.container else {
            return Ok(false);
        };
        let file = row.file.id;
        let lookups = &self.after.engine.question().lookups;
        let holder = lookups.declaration(SymbolId { file, local })?;
        Ok(holder.is_some_and(|one| one.declaration.kind == DeclarationKind::Implementation))
    }

    /// Why a file that was read may give a type the member from outside. In some languages any code can do
    /// that, and what it gives is not found as a member of the type.
    fn given_from_outside(
        &self,
        file: &Arc<SourceFile>,
        lost: &Lost,
        holders: &BTreeSet<String>,
    ) -> Result<Option<Gap>, EngineError> {
        if holders.is_empty() || !takes_members_from_outside(&file.language) {
            return Ok(None);
        }
        let Some(facts) = self.after.engine.question().lookups.facts(file)? else {
            return Ok(None);
        };
        let is_beside = |id: LocalId| {
            let is_itself = lost.holder.now
                == Some(SymbolId {
                    file: file.id,
                    local: id,
                });
            let holder = facts.declaration(id).filter(|_| !is_itself);
            holder.is_some_and(|holder| holders.contains(&holder.name))
        };
        let is_declared = |one: &&Declaration| {
            lost.names.contains(&one.name) && one.container.is_some_and(is_beside)
        };
        let is_assigned = |one: &&Reference| {
            matches!(one.role, ReferenceRole::Field | ReferenceRole::Value)
                && lost.names.contains(&one.name)
                && match &one.target {
                    Target::Member { receiver, name: _ } => may_be_type(receiver, holders),
                    Target::Path(_) | Target::Dynamic => false,
                }
        };
        let declared = facts.declarations.iter().find(is_declared);
        let assigned = facts.references.iter().find(is_assigned);
        let site = declared
            .map(|one| one.site)
            .or(assigned.map(|one| one.site));
        if let Some(site) = site {
            let at = Spot {
                file: Arc::clone(file),
                site,
            };
            return Ok(Some(at.gap(GapReason::DynamicRegistration, None)));
        }
        let mut references = facts.references.iter();
        let is_named = facts.words.iter().any(|word| holders.contains(word))
            || references.any(|one| holders.contains(&one.name));
        // `{ run }` gives a member the name of the value that stands there.
        let is_value = |one: &Reference| {
            one.role == ReferenceRole::Value && matches!(one.target, Target::Path(_))
        };
        let mut values = facts.references.iter().filter(|one| is_value(one));
        let has_word = facts.words.iter().any(|word| lost.names.contains(word))
            || values.any(|one| lost.names.contains(&one.name));
        Ok((is_named && has_word).then(|| Gap {
            path: Some(file.path.clone()),
            ..Gap::new(GapReason::DynamicRegistration)
        }))
    }

    /// Whether what was not read at a path may be code of a language that shares modules with this one. In a
    /// directory that may not be opened anything can stand.
    pub fn may_hide_code(
        &self,
        path: &RelativePath,
        shared: &Language,
    ) -> Result<bool, EngineError> {
        Ok(self.delta.closed.contains(path) || self.may_be_code(path, shared)?)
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
        for &path in &changed {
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
        all.extend(self.expanding(&changed)?);
        Ok(self.all.get_or_init(|| all))
    }

    /// The files that are as they were and call a macro outside every function that may stand for something
    /// else now, each with the first such call.
    fn expanding(&self, changed: &BTreeSet<&RelativePath>) -> Result<Vec<Changed>, EngineError> {
        let lookups = &self.after.engine.question().lookups;
        let mut found = BTreeMap::new();
        for name in self.rewritten(changed)? {
            let calls = lookups.references_named(&name, None, usize::MAX)?;
            let calls = calls.rows.into_iter();
            let calls = calls.filter(|call| {
                call.reference.role == ReferenceRole::Macro && !changed.contains(&call.file.path)
            });
            for call in calls {
                go_on(self.after.engine.budget())?;
                let site = call.reference.site;
                let skeleton = lookups.skeleton(&call.file)?;
                let mut outside = skeleton.iter().flat_map(|skeleton| &skeleton.macros);
                if !outside.any(|one| one.site == site) {
                    continue;
                }
                let first = found
                    .entry(call.file.path.clone())
                    .or_insert_with(|| (Arc::clone(&call.file), site));
                first.1 = first.1.min(site);
            }
        }
        let found = found.into_values().map(|(file, site)| {
            let at = Spot {
                file: Arc::clone(&file),
                site,
            };
            Changed::Expanding(file, at.gap(GapReason::MacroCall, None))
        });
        Ok(found.collect())
    }

    /// The names of the macros that may stand for something else now: those that a changed file declares in
    /// one of the states, and those whose own file has the name of such a one, since they may call it.
    fn rewritten(
        &self,
        changed: &BTreeSet<&RelativePath>,
    ) -> Result<BTreeSet<String>, EngineError> {
        let mut waiting = Vec::new();
        for path in self
            .delta
            .files
            .iter()
            .filter_map(|file| file.before.as_ref())
        {
            waiting.extend(macros_in(self.before, path)?);
        }
        for path in changed {
            waiting.extend(macros_in(self.after, path)?);
        }
        let lookups = &self.after.engine.question().lookups;
        let mut names = BTreeSet::new();
        while let Some(name) = waiting.pop() {
            go_on(self.after.engine.budget())?;
            if names.contains(&name) {
                continue;
            }
            for path in lookups.mentions(&name, usize::MAX)?.rows {
                waiting.extend(macros_in(self.after, &path)?);
            }
            let aliases = lookups.aliases(&name)?;
            waiting.extend(aliases.iter().filter_map(|row| row.import.name.clone()));
            names.insert(name);
        }
        Ok(names)
    }
}

/// The path of the type that an alias stands for, and the name of the alias.
fn alias_of(declaration: &Declaration) -> Option<(&NamePath, &String)> {
    let TermKind::Named { path, .. } = &declaration.result.kind else {
        return None;
    };
    (declaration.kind == DeclarationKind::Alias).then_some((path, &declaration.name))
}

/// The names of the macros that a file declares.
fn macros_in<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    path: &RelativePath,
) -> Result<Vec<String>, EngineError> {
    let lookups = &view.engine.question().lookups;
    let Some(row) = lookups.file(path)? else {
        return Ok(Vec::new());
    };
    let declared = lookups.declared_in(&row.file)?;
    let macros = declared.iter().filter(|one| {
        one.declaration.kind == DeclarationKind::Function && Wanted::Macro.may_mean(one)
    });
    Ok(macros.map(|one| one.declaration.name.clone()).collect())
}

/// Whether code outside of a type can give it members while the program runs, or in a declaration that
/// is joined with it.
fn takes_members_from_outside(language: &Language) -> bool {
    offers_by_code(language) || *language == Language::python()
}

/// Whether something may be a type with one of these names and not a value of it. What is assigned to a
/// value is no member of its type.
fn may_be_type(term: &Term, names: &BTreeSet<String>) -> bool {
    let is_named = |path: &NamePath| {
        names.contains(&path.written) || names.iter().any(|name| path.may_lead_to(name))
    };
    match &term.kind {
        TermKind::Unknown(_) => true,
        TermKind::ValueOf(path) => is_named(path),
        TermKind::Class(of) => match &of.kind {
            TermKind::Named { path, .. } | TermKind::ValueOf(path) => is_named(path),
            TermKind::Unknown(_)
            | TermKind::Null
            | TermKind::Builtin(_)
            | TermKind::Parameter { .. }
            | TermKind::This
            | TermKind::Parent
            | TermKind::Class(_)
            | TermKind::Function { .. }
            | TermKind::ResultOf(_)
            | TermKind::Member { .. }
            | TermKind::Element(_)
            | TermKind::Place { .. }
            | TermKind::Awaited(_)
            | TermKind::Union(_)
            | TermKind::Without { .. }
            | TermKind::Only { .. }
            | TermKind::AsContract { .. } => true,
        },
        TermKind::Member { receiver, name } if name == PROTOTYPE => {
            // Only a class has one, and what a call gives may be any class.
            matches!(receiver.kind, TermKind::ResultOf(_)) || may_be_type(receiver, names)
        }
        TermKind::Member { name, .. } => names.contains(name),
        TermKind::Union(variants) => variants.iter().any(|one| may_be_type(one, names)),
        TermKind::Without { term, .. } | TermKind::Only { term, .. } => may_be_type(term, names),
        TermKind::AsContract { of, .. } => may_be_type(of, names),
        TermKind::Null
        | TermKind::Builtin(_)
        | TermKind::Named { .. }
        | TermKind::Parameter { .. }
        | TermKind::This
        | TermKind::Parent
        | TermKind::Function { .. }
        | TermKind::ResultOf(_)
        | TermKind::Element(_)
        | TermKind::Place { .. }
        | TermKind::Awaited(_) => false,
    }
}
