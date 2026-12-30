//! Through what of a file code came to definitions, and what of it a change closed.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::evidence::{Evidence, Step, StepKind};
use yw_code_model::facts::{
    Condition, Declaration, DeclarationKind, FileFacts, FileModule, Import, ModuleRef, NamePath,
    Visibility,
};
use yw_code_model::names::RelativePath;
use yw_code_model::place::Site;
use yw_code_model::reader::{
    DeclarationRow, FileRow, GraphReader, ResolvedTarget, SourceFile, SymbolId,
};

use crate::engine::Engine;
use crate::entering::whole_module;
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::modules::{Followed, stands_in};
use crate::wanted::{Wanted, is_type};

/// A file before and after a change, in those of the two states that have it.
pub(crate) type Pair = (Option<Arc<FileRow>>, Option<Arc<FileRow>>);

/// A name that a file passes on, wherever in a module of it that is said.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Offered<'f> {
    name: Option<&'f str>,
    path: &'f NamePath,
    everything: bool,
    conditions: &'f [Condition],
    /// The module inside the file that passes it on.
    inside: Option<String>,
}

/// What a change closed or made lead elsewhere, as far as the files that it changed say.
#[derive(Default)]
pub(crate) struct Closed {
    /// The imports that passed names on, each by its file and its place there.
    imports: BTreeSet<(RelativePath, Site)>,
    /// The files of each module that is declared otherwise than before, and of those below it.
    children: Vec<BTreeSet<RelativePath>>,
    /// The files of the new state of each module that nothing declares any more.
    cut_off: Vec<BTreeSet<RelativePath>>,
    /// The definitions of the old state to which it led.
    pub ends: BTreeMap<SymbolId, Arc<DeclarationRow>>,
}

/// Whether a use came through something that is closed now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Passed {
    Through,
    Beside,
    /// Only a build says where it led, and a build does not say on which way.
    Unknown,
}

/// The names of a file whose ends are looked for; none for all of them.
type Names<'n> = Option<&'n BTreeSet<String>>;

/// Looks for the definitions to which files let others through, in one state.
struct Ends<'c, 'e, R: GraphReader + ?Sized> {
    engine: &'c Engine<'e, R>,
    closed: &'c mut Closed,
    /// The modules of which what they offer was taken already.
    seen: BTreeSet<FileModule>,
    /// The modules of which everything was taken already, and of those below them.
    whole: BTreeSet<FileModule>,
}

impl<'f> Offered<'f> {
    /// Everything that a file passes on.
    pub fn all(facts: &'f FileFacts) -> Vec<Self> {
        let exported = facts.imports.iter().filter(|import| import.exported);
        exported.map(|import| Self::of(import, facts)).collect()
    }

    fn of(import: &'f Import, facts: &FileFacts) -> Self {
        let holds = |one: &&Declaration| {
            one.kind == DeclarationKind::Module && one.extent.holds(import.site.span)
        };
        let holder = facts.declarations.iter().filter(holds);
        let holder = holder.min_by_key(|one| one.extent.len());
        Self {
            name: import.name.as_deref(),
            path: &import.path,
            everything: import.everything,
            conditions: &import.conditions,
            inside: holder.and_then(|holder| facts.qualified(holder.id)),
        }
    }

    /// Whether it is everything of a module, name by name.
    const fn is_glob(&self) -> bool {
        self.everything && self.name.is_none()
    }
}

impl Closed {
    /// Finds what the files that changed let through before and do not, or not surely the same way,
    /// after it. It may hold more than is closed: what became of a use is asked for each of them.
    pub fn between<R: GraphReader + ?Sized>(
        before: &Engine<'_, R>,
        after: &Engine<'_, R>,
        files: &[Pair],
    ) -> Result<Self, EngineError> {
        let mut closed = Self::default();
        for (old, new) in files {
            let Some(old) = old else {
                continue;
            };
            let Some(facts) = before.question().lookups.facts(&old.file)? else {
                continue;
            };
            let new_facts = match new {
                Some(new) => after.question().lookups.facts(&new.file)?,
                None => None,
            };
            let is_in_place = new
                .as_ref()
                .is_some_and(|new| new.file.module == old.file.module);
            let there = new_facts.as_deref().filter(|_| is_in_place);
            closed.close_imports(before, &old.file, &facts, there)?;
            closed.close_children((before, after), &facts, new_facts.as_deref())?;
        }
        Ok(closed)
    }

    fn close_imports<R: GraphReader + ?Sized>(
        &mut self,
        before: &Engine<'_, R>,
        file: &Arc<SourceFile>,
        facts: &FileFacts,
        there: Option<&FileFacts>,
    ) -> Result<(), EngineError> {
        let old: BTreeSet<Offered<'_>> = Offered::all(facts).into_iter().collect();
        let new: BTreeSet<Offered<'_>> = there
            .map(Offered::all)
            .unwrap_or_default()
            .into_iter()
            .collect();
        // A name that the file has now stands before what came in with everything of a module, and
        // beside what has the same name.
        let mut added = new_names(facts, there);
        let mut has_new_glob = false;
        for offered in new.difference(&old) {
            has_new_glob |= offered.is_glob();
            added.extend(offered.name.map(str::to_owned));
        }
        for import in facts.imports.iter().filter(|import| import.exported) {
            let offered = Offered::of(import, facts);
            let is_gone = !new.contains(&offered);
            let names = match offered.name {
                _ if is_gone => None,
                Some(name) if added.contains(name) => None,
                None if offered.is_glob() && has_new_glob => None,
                None if offered.is_glob() && !added.is_empty() => Some(&added),
                Some(_) | None => continue,
            };
            self.imports.insert((file.path.clone(), import.site));
            Ends::of(before, self).behind(import, file, names)?;
        }
        Ok(())
    }

    fn close_children<R: GraphReader + ?Sized>(
        &mut self,
        (before, after): (&Engine<'_, R>, &Engine<'_, R>),
        old: &FileFacts,
        new: Option<&FileFacts>,
    ) -> Result<(), EngineError> {
        for child in &old.children {
            let ModuleRef::Tree(path) = &child.module else {
                continue;
            };
            let was = declarations_of(before, path, Some(old))?;
            let is = declarations_of(after, path, new)?;
            if was == is {
                continue;
            }
            let files = files_below(before, path)?;
            for file in &files {
                Ends::of(before, self).in_file(file)?;
            }
            self.children.push(paths(&files));
            if is.is_empty() {
                self.cut_off.push(paths(&files_below(after, path)?));
            }
        }
        Ok(())
    }

    /// Whether a use of the old state came through something that is closed now.
    pub fn passed(&self, evidence: &[Evidence], user: &RelativePath) -> Passed {
        if self.imports.is_empty() && self.children.is_empty() {
            return Passed::Beside;
        }
        let mut chains = chains(evidence).peekable();
        if chains.peek().is_none() {
            return Passed::Unknown;
        }
        let is_closed = |step: &Step| {
            step.what == StepKind::Reexport
                && self.imports.contains(&(step.path.clone(), step.site))
        };
        let has_passed = |steps: &[Step]| {
            steps.iter().any(is_closed)
                || self.children.iter().any(|files| enters(steps, files, user))
        };
        if chains.any(has_passed) {
            Passed::Through
        } else {
            Passed::Beside
        }
    }

    /// Whether a use of the new state leads into a module that nothing declares any more. The place
    /// of a file gives it a module whether another file declares it or not.
    pub fn is_cut_off(
        &self,
        target: &ResolvedTarget,
        at: &RelativePath,
        user: &RelativePath,
    ) -> bool {
        self.cut_off.iter().any(|files| {
            let mut chains = chains(&target.evidence).peekable();
            let has_chains = chains.peek().is_some();
            !files.contains(user)
                && (files.contains(at)
                    || (has_chains && chains.all(|steps| enters(steps, files, user))))
        })
    }
}

impl<'c, 'e, R: GraphReader + ?Sized> Ends<'c, 'e, R> {
    const fn of(engine: &'c Engine<'e, R>, closed: &'c mut Closed) -> Self {
        Self {
            engine,
            closed,
            seen: BTreeSet::new(),
            whole: BTreeSet::new(),
        }
    }

    /// Everything that a file declares or passes on.
    fn in_file(&mut self, file: &Arc<SourceFile>) -> Result<(), EngineError> {
        for row in self.engine.question().lookups.declared_in(file)? {
            self.add(row)?;
        }
        for import in self.exports_of(file)? {
            self.behind(&import, file, None)?;
        }
        Ok(())
    }

    /// Everything to which an import leads.
    fn behind(
        &mut self,
        import: &Import,
        file: &Arc<SourceFile>,
        names: Names<'_>,
    ) -> Result<(), EngineError> {
        let mut waiting = vec![(import.clone(), Arc::clone(file))];
        while let Some((import, file)) = waiting.pop() {
            let at = Spot {
                file,
                site: import.site,
            };
            if !(import.everything && import.name.is_none()) {
                waiting.extend(self.named(&import, &at)?);
                continue;
            }
            for candidate in &import.path.candidates {
                let module = whole_module(candidate);
                for module in self.engine.question().modules_meant(&module, &at)? {
                    if self.seen.insert(module.clone()) {
                        waiting.extend(self.in_module(&module, &at, names)?);
                    }
                }
            }
        }
        Ok(())
    }

    /// What an import that gives one name leads to: definitions, or everything of a module and of
    /// those below it.
    fn named(
        &mut self,
        import: &Import,
        at: &Spot,
    ) -> Result<Vec<(Import, Arc<SourceFile>)>, EngineError> {
        let question = self.engine.question();
        let leads = if import.everything {
            question.whole(import, at, &mut Followed::default())?
        } else {
            question.lead(&import.path, at, Wanted::Anything)?
        };
        for lead in leads.found {
            self.add(lead.row)?;
        }
        let mut passed_on = Vec::new();
        for lead in leads.modules {
            if !self.whole.insert(lead.module.clone()) {
                continue;
            }
            let files = match &lead.module {
                FileModule::Tree(path) => files_below(self.engine, path)?,
                FileModule::Named(_) => Vec::new(),
            };
            let files = if files.is_empty() {
                question.files_with(&lead.module, at)?
            } else {
                files
            };
            for file in files {
                for row in question.lookups.declared_in(&file)? {
                    self.add(row)?;
                }
                let exports = self.exports_of(&file)?.into_iter();
                passed_on.extend(exports.map(|import| (import, Arc::clone(&file))));
            }
        }
        Ok(passed_on)
    }

    /// Takes what a module offers itself, and gives the imports with which it passes on more.
    fn in_module(
        &mut self,
        module: &FileModule,
        at: &Spot,
        names: Names<'_>,
    ) -> Result<Vec<(Import, Arc<SourceFile>)>, EngineError> {
        let is_sought = |name: &str| names.is_none_or(|names| names.contains(name));
        let mut passed_on = Vec::new();
        for file in self.engine.question().files_with(module, at)? {
            for row in self.engine.question().lookups.declared_in(&file)? {
                let declaration = &row.declaration;
                if declaration.container.is_none()
                    && declaration.visibility != Visibility::Private
                    && is_sought(&declaration.name)
                    && stands_in(&row, module)
                {
                    self.add(row)?;
                }
            }
            for import in self.exports_of(&file)? {
                if import.name.as_deref().is_none_or(is_sought) {
                    passed_on.push((import, Arc::clone(&file)));
                }
            }
        }
        Ok(passed_on)
    }

    fn exports_of(&self, file: &SourceFile) -> Result<Vec<Import>, EngineError> {
        let imports = self.engine.question().lookups.imports(file)?;
        let exported = imports.iter().filter(|import| import.exported);
        Ok(exported.cloned().collect())
    }

    /// Takes a definition, and the members of a type, to which its name is the way.
    fn add(&mut self, row: Arc<DeclarationRow>) -> Result<(), EngineError> {
        if !Wanted::Anything.admits(row.declaration.kind)
            || self.closed.ends.contains_key(&row.id())
        {
            return Ok(());
        }
        if is_type(row.declaration.kind) {
            for member in self.engine.question().members_of_type(&row)? {
                self.closed.ends.insert(member.id(), member);
            }
        }
        self.closed.ends.insert(row.id(), row);
        Ok(())
    }
}

/// The names that a file declares now, outside every definition, and did not before.
fn new_names(old: &FileFacts, new: Option<&FileFacts>) -> BTreeSet<String> {
    let names = |facts: &FileFacts| -> BTreeSet<(DeclarationKind, String)> {
        let outside = facts
            .declarations
            .iter()
            .filter(|one| one.container.is_none());
        outside.map(|one| (one.kind, one.name.clone())).collect()
    };
    let old = names(old);
    let new = new.map(names).unwrap_or_default();
    new.difference(&old).map(|(_, name)| name.clone()).collect()
}

/// The conditions of each declaration of a module by the files above it, or by one that is given.
fn declarations_of<R: GraphReader + ?Sized>(
    state: &Engine<'_, R>,
    path: &[String],
    also: Option<&FileFacts>,
) -> Result<BTreeSet<BTreeSet<Condition>>, EngineError> {
    let mut found = BTreeSet::new();
    let mut look_in = |facts: &FileFacts| {
        for child in &facts.children {
            if matches!(&child.module, ModuleRef::Tree(module) if module == path) {
                found.insert(child.conditions.iter().cloned().collect());
            }
        }
    };
    also.into_iter().for_each(&mut look_in);
    let question = state.question();
    let mut above = path;
    while let Some((_, rest)) = above.split_last() {
        above = rest;
        for row in question
            .lookups
            .files_of(&FileModule::Tree(above.to_vec()))?
            .iter()
        {
            if let Some(facts) = question.lookups.facts(&row.file)? {
                look_in(&facts);
            }
        }
    }
    Ok(found)
}

/// The files of a module and of every module that one of them declares.
fn files_below<R: GraphReader + ?Sized>(
    state: &Engine<'_, R>,
    path: &[String],
) -> Result<Vec<Arc<SourceFile>>, EngineError> {
    let question = state.question();
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    let mut waiting = vec![path.to_vec()];
    while let Some(path) = waiting.pop() {
        if !seen.insert(path.clone()) {
            continue;
        }
        for row in question.lookups.files_of(&FileModule::Tree(path))?.iter() {
            if let Some(facts) = question.lookups.facts(&row.file)? {
                for child in &facts.children {
                    if let ModuleRef::Tree(path) = &child.module {
                        waiting.push(path.clone());
                    }
                }
            }
            files.push(Arc::clone(&row.file));
        }
    }
    Ok(files)
}

fn paths(files: &[Arc<SourceFile>]) -> BTreeSet<RelativePath> {
    files.iter().map(|file| file.path.clone()).collect()
}

/// The ways that the text states.
fn chains(evidence: &[Evidence]) -> impl Iterator<Item = &[Step]> {
    evidence.iter().filter_map(|one| match one {
        Evidence::Declared { steps } => Some(steps.as_slice()),
        Evidence::Build { .. }
        | Evidence::Adapter { .. }
        | Evidence::Manifest { .. }
        | Evidence::Interface { .. }
        | Evidence::Coverage { .. }
        | Evidence::Name
        | Evidence::Other => None,
    })
}

/// Whether a way leads from outside into some files.
fn enters(steps: &[Step], files: &BTreeSet<RelativePath>, user: &RelativePath) -> bool {
    let is_there = |step: &Step| {
        let to = step.address.as_ref().map(|address| &address.path);
        files.contains(&step.path) || to.is_some_and(|path| files.contains(path))
    };
    !files.contains(user) && steps.iter().any(is_there)
}
