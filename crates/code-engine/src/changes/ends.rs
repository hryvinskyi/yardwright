//! Whether a name that is reached by another path now leads to what it led to.
//!
//! A module moves, or one passes on what another has, and the imports follow. The code means what it did
//! then. Only what is certain counts: the same definitions or whole modules on both sides under the same
//! conditions and with the same doubts, or the same name in the same module of a package that is not here
//! or of the library of the language. A name that leads nowhere on both sides is the same while the file
//! has it from where it did, or from what lies the same way beside it when the file moved.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::facts::{Candidate, Condition, FileModule, ModuleRef, NameGround, NamePath};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Directory, Ecosystem, RelativePath};
use yw_code_model::reader::{DeclarationRow, FileId, GraphReader, ReferenceRow, SymbolId};

use super::names::{Named, Names, Path, Purpose};
use crate::delta::Delta;
use crate::engine::Engine;
use crate::entering::whole_module;
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::lookups::go_on;
use crate::modules::{Followed, Sees, Sought};
use crate::pairing::Pairing;
use crate::trail::{Leads, Trail};
use crate::wanted::Wanted;

/// Finds where the names of two states lead, each path of a module once.
pub(super) struct Ends<'c, 'r, R: GraphReader + ?Sized> {
    before: &'c Engine<'r, R>,
    after: &'c Engine<'r, R>,
    pairing: &'c Pairing,
    /// The files of the old state that are not as they were, each with its path in the new one.
    changed: BTreeMap<&'c RelativePath, Option<&'c RelativePath>>,
    known: RefCell<BTreeMap<Asked<'c>, bool>>,
}

/// Two paths, each with the module that it is written in.
type Asked<'c> = (Place<'c>, Place<'c>, Wish);

type Place<'c> = (FileId, &'c [String], &'c NamePath);

/// As what a path is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Wish {
    /// As a type, by the rules that its language has for them.
    Type,
    Other(Wanted),
}

/// Where a path leads, in words that both states share.
#[derive(Default, PartialEq, Eq)]
struct End {
    /// The definitions, by what they are in the new state.
    found: BTreeMap<SymbolId, HangsOn>,
    /// The whole modules, by what each is made of in the new state.
    modules: BTreeMap<BTreeSet<Part>, HangsOn>,
    outside: BTreeSet<Outside>,
    doubts: BTreeSet<Doubt>,
}

/// A part of a module.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    File(RelativePath),
    /// A module inside a file.
    Inside(SymbolId),
}

/// The conditions and the doubts of a way.
type HangsOn = (BTreeSet<Condition>, BTreeSet<Doubt>);

/// A name in a module of a package that is not here. The library of the language is in no ecosystem.
type Outside = (Option<Ecosystem>, String, Option<ModuleRef>, String);

type Doubt = (GapReason, Option<String>);

#[derive(Clone, Copy)]
enum Side {
    Before,
    After,
}

/// Where a path of one state is written.
type Written<'n, 'c> = ((&'n Names<'c>, &'n Named<'c>), &'c NamePath);

/// From where a file has a name.
struct Source<'p> {
    module: &'p ModuleRef,
    name: &'p str,
    conditions: &'p [Condition],
    /// How far the way goes up from the module of the file, and where it goes from there.
    way: Option<(usize, Vec<&'p String>)>,
}

impl<'p> Source<'p> {
    fn of(candidate: &'p Candidate, own: &FileModule) -> Self {
        let way = match (own, &candidate.module) {
            (FileModule::Tree(own), ModuleRef::Tree(path)) => {
                let shared = own.iter().zip(path).take_while(|(own, one)| own == one);
                let shared = shared.count();
                Some((own.len() - shared, path.iter().skip(shared).collect()))
            }
            (
                FileModule::Tree(_) | FileModule::Named(_),
                ModuleRef::Tree(_)
                | ModuleRef::Root(_)
                | ModuleRef::Absolute(_)
                | ModuleRef::Named(_)
                | ModuleRef::Package { .. },
            ) => None,
        };
        Self {
            module: &candidate.module,
            name: &candidate.name,
            conditions: &candidate.conditions,
            way,
        }
    }
}

impl End {
    fn is_nowhere(&self) -> bool {
        self.found.is_empty() && self.modules.is_empty() && self.outside.is_empty()
    }
}

impl<'c, 'r, R: GraphReader + ?Sized> Ends<'c, 'r, R> {
    pub fn between(
        (before, after): (&'c Engine<'r, R>, &'c Engine<'r, R>),
        pairing: &'c Pairing,
        delta: &'c Delta,
    ) -> Self {
        let changed = delta.files.iter();
        let changed = changed.filter_map(|file| Some((file.before.as_ref()?, file.after.as_ref())));
        Self {
            before,
            after,
            pairing,
            changed: changed.collect(),
            known: RefCell::new(BTreeMap::new()),
        }
    }

    /// The names of a piece of code that mean something else in the new state, or may do so.
    pub fn others(
        &self,
        old: &Names<'c>,
        new: &Names<'c>,
    ) -> Result<BTreeSet<&'c str>, EngineError> {
        let mut others = BTreeSet::new();
        for name in old.others(new) {
            if !self.means_the_same(name, old, new)? {
                others.insert(name);
            }
        }
        Ok(others)
    }

    /// Whether a name leads at each of its places to what it led to there.
    fn means_the_same(
        &self,
        name: &str,
        old: &Names<'c>,
        new: &Names<'c>,
    ) -> Result<bool, EngineError> {
        let (places, new_places) = (old.places(name), new.places(name));
        let (places, new_places): (Vec<_>, Vec<_>) = (places.collect(), new_places.collect());
        if places.len() != new_places.len() {
            return Ok(false);
        }
        for (one, other) in places.into_iter().zip(new_places) {
            if !one.is_like(other) {
                return Ok(false);
            }
            for (path, new_path) in one.paths.iter().zip(&other.paths) {
                if !self.lead_to_one(((old, one), *path), ((new, other), *new_path))? {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    fn lead_to_one(
        &self,
        (old, path): ((&Names<'c>, &Named<'c>), Path<'c>),
        (new, new_path): ((&Names<'c>, &Named<'c>), Path<'c>),
    ) -> Result<bool, EngineError> {
        go_on(self.after.budget())?;
        let wishes = (wish(old, path.purpose), wish(new, new_path.purpose));
        if wishes.0 != wishes.1 {
            return Ok(false);
        }
        // Outside every definition the module inside the file is not known here.
        let asked = old.0.inside.zip(new.0.inside).map(|(inside, new_inside)| {
            let one = (old.0.file.id, inside, path.path);
            let other = (new.0.file.id, new_inside, new_path.path);
            (one, other, wishes.0)
        });
        let known = asked.and_then(|asked| self.known.borrow().get(&asked).copied());
        if let Some(known) = known {
            return Ok(known);
        }
        let is_one = match self.end(Side::Before, old, path.path, wishes.0)? {
            Some(one) => {
                let other = self.end(Side::After, new, new_path.path, wishes.1)?;
                other.is_some_and(|other| other == one)
                    && (!one.is_nowhere()
                        || self.is_had_alike((old, path.path), (new, new_path.path), wishes.0)?)
            }
            None => false,
        };
        if let Some(asked) = asked {
            self.known.borrow_mut().insert(asked, is_one);
        }
        Ok(is_one)
    }

    /// Whether both states have a name from the same places, of which none is known to hold it.
    fn is_had_alike(
        &self,
        old: Written<'_, 'c>,
        new: Written<'_, 'c>,
        wish: Wish,
    ) -> Result<bool, EngineError> {
        let before = sources(self.before, old, wish)?;
        let after = sources(self.after, new, wish)?;
        if before.len() != after.len() {
            return Ok(false);
        }
        for one in &before {
            let mut is_there = false;
            for other in &after {
                is_there |= self.is_one_source(one, other)?;
            }
            if !is_there {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether two sources are one, also when it moved together with the file. What is known to stand
    /// where it was did not move.
    fn is_one_source(&self, one: &Source<'_>, other: &Source<'_>) -> Result<bool, EngineError> {
        if (one.name, one.conditions) != (other.name, other.conditions) {
            return Ok(false);
        }
        if one.module == other.module {
            return Ok(true);
        }
        let (ModuleRef::Tree(path), Some(way)) = (one.module, &one.way) else {
            return Ok(false);
        };
        if other.way.as_ref() != Some(way) {
            return Ok(false);
        }
        let path = path.join("/");
        let (Ok(path), Ok(inside)) = (RelativePath::parse(&path), Directory::try_from(path)) else {
            return Ok(false);
        };
        // The import may leave out the ending of the file, and nothing may read that file as code.
        let is_it = |file: &RelativePath| {
            let behind = file.file_name().strip_prefix(path.file_name());
            behind.is_some_and(|behind| behind.is_empty() || behind.starts_with('.'))
        };
        let lookups = &self.after.question().lookups;
        let beside = lookups.files_in(&path.directory())?;
        let stayed = beside.iter().any(|one| is_it(&one.file.path));
        Ok(!stayed && lookups.files_in(&inside)?.is_empty())
    }

    /// Where a path of one state leads; none when that is something that the new state does not surely have,
    /// or of which nobody knows what it is.
    fn end(
        &self,
        side: Side,
        (names, named): (&Names<'_>, &Named<'_>),
        path: &NamePath,
        wish: Wish,
    ) -> Result<Option<End>, EngineError> {
        let engine = match side {
            Side::Before => self.before,
            Side::After => self.after,
        };
        let at = Spot {
            file: Arc::clone(names.file),
            site: named.site,
        };
        let (leads, path) = lead_as_stated(engine, &at, path, wish)?;
        let mut end = End::default();
        for lead in &leads.found {
            let Some(id) = self.id_after(&lead.row, side)? else {
                return Ok(None);
            };
            end.found.insert(id, hangs_on(&lead.trail));
        }
        for lead in &leads.modules {
            let Some(parts) = self.parts_of(engine, &lead.module, &at, side)? else {
                return Ok(None);
            };
            end.modules.insert(parts, hangs_on(&lead.trail));
        }
        for one in &leads.missing {
            if let Some(to) = &one.outside {
                end.outside.insert((
                    Some(to.ecosystem.clone()),
                    to.package.clone(),
                    to.module.clone(),
                    to.name.clone(),
                ));
            } else if let Some((library, stated)) = in_library(&path, &one.gap) {
                end.outside.insert((
                    None,
                    library.clone(),
                    Some(stated.module.clone()),
                    stated.name.clone(),
                ));
            } else if one.gap.reason == GapReason::ExternalPackage && leads.leads_nowhere() {
                // Only the package is known, and not what of it the name means.
                return Ok(None);
            } else {
                end.doubts.insert(doubt(one.gap.clone()));
            }
        }
        Ok(Some(end))
    }

    /// What a module is made of; none when a part of it is not there any more, or nothing is known of it.
    fn parts_of(
        &self,
        engine: &Engine<'_, R>,
        module: &FileModule,
        at: &Spot,
        side: Side,
    ) -> Result<Option<BTreeSet<Part>>, EngineError> {
        let question = engine.question();
        let mut parts = BTreeSet::new();
        for row in question.lookups.files_of(module)?.iter() {
            let path = &row.file.path;
            let now = match side {
                Side::Before => self.changed.get(path).copied().unwrap_or(Some(path)),
                Side::After => Some(path),
            };
            let Some(now) = now else {
                return Ok(None);
            };
            parts.insert(Part::File(now.clone()));
        }
        if parts.is_empty() {
            for row in question.inner_modules(module, &at.file.language)?.rows {
                let Some(id) = self.id_after(&row, side)? else {
                    return Ok(None);
                };
                parts.insert(Part::Inside(id));
            }
        }
        Ok((!parts.is_empty()).then_some(parts))
    }

    /// What a definition of one of the states is in the new one.
    fn id_after(&self, row: &DeclarationRow, side: Side) -> Result<Option<SymbolId>, EngineError> {
        match side {
            Side::Before => self.counterpart(row),
            Side::After => Ok(Some(row.id())),
        }
    }

    /// The definition of the new state that a definition of the old one is.
    fn counterpart(&self, row: &DeclarationRow) -> Result<Option<SymbolId>, EngineError> {
        if let Some((_, new)) = self.pairing.pairs.get(&row.id()) {
            return Ok(Some(new.id()));
        }
        if self.changed.contains_key(&row.file.path) {
            return Ok(None);
        }
        // A file with the same bytes declares the same.
        let file = self.after.question().lookups.file(&row.file.path)?;
        Ok(file.map(|new| SymbolId {
            file: new.file.id,
            local: row.declaration.id,
        }))
    }
}

fn wish((names, named): (&Names<'_>, &Named<'_>), purpose: Purpose) -> Wish {
    match (purpose, named.reference) {
        (Purpose::Type, _) | (Purpose::Use, None) => Wish::Type,
        (Purpose::Value, _) => Wish::Other(Wanted::Value),
        (Purpose::Result, _) => Wish::Other(Wanted::Called),
        (Purpose::Use, Some(reference)) => Wish::Other(Wanted::by(&ReferenceRow {
            file: Arc::clone(names.file),
            reference: reference.clone(),
        })),
    }
}

fn lead<R: GraphReader + ?Sized>(
    engine: &Engine<'_, R>,
    at: &Spot,
    path: &NamePath,
    wish: Wish,
) -> Result<Leads, EngineError> {
    match wish {
        Wish::Type => engine.question().type_named(path, at, Wanted::Type),
        Wish::Other(wanted) => engine.question().lead(path, at, wanted),
    }
}

/// Where a path leads, with what of the path led there. A module that is taken in as a whole may bring what
/// the path of an import begins with, and that counts only where something is found by it.
fn lead_as_stated<'p, R: GraphReader + ?Sized>(
    engine: &Engine<'_, R>,
    at: &Spot,
    path: &'p NamePath,
    wish: Wish,
) -> Result<(Leads, Cow<'p, NamePath>), EngineError> {
    let leads = lead(engine, at, path, wish)?;
    if let Some(stated) = without_beginnings(engine, at, path)? {
        let plain = lead(engine, at, &stated, wish)?;
        if ends_of(&plain) == ends_of(&leads) {
            return Ok((plain, Cow::Owned(stated)));
        }
    }
    Ok((leads, Cow::Borrowed(path)))
}

fn ends_of(leads: &Leads) -> (BTreeSet<SymbolId>, BTreeSet<&FileModule>) {
    let found = leads.found.iter().map(|lead| lead.row.id());
    let modules = leads.modules.iter().map(|lead| &lead.module);
    (found.collect(), modules.collect())
}

/// An imported path without the candidates by which a module that is taken in as a whole brings only what
/// the path begins with; none when it has no such candidate.
fn without_beginnings<R: GraphReader + ?Sized>(
    engine: &Engine<'_, R>,
    at: &Spot,
    path: &NamePath,
) -> Result<Option<NamePath>, EngineError> {
    let has = |ground| path.candidates.iter().any(|one| one.ground == ground);
    if !has(NameGround::Glob) || !has(NameGround::Import) {
        return Ok(None);
    }
    let imports = engine.question().lookups.imports(&at.file)?;
    let whole = imports
        .iter()
        .filter(|import| import.everything && import.name.is_none());
    let whole = whole.flat_map(|import| &import.path.candidates);
    let whole: Vec<ModuleRef> = whole.map(whole_module).collect();
    let is_beginning = |one: &Candidate| {
        one.ground == NameGround::Glob
            && !whole.contains(&one.module)
            && whole.iter().any(|above| is_inside(&one.module, above))
    };
    let mut stated = path.clone();
    stated.candidates.retain(|one| !is_beginning(one));
    Ok((stated.candidates.len() < path.candidates.len()).then_some(stated))
}

fn is_inside(module: &ModuleRef, above: &ModuleRef) -> bool {
    match (module, above) {
        (ModuleRef::Tree(path), ModuleRef::Tree(above))
        | (ModuleRef::Root(path), ModuleRef::Root(above))
        | (ModuleRef::Absolute(path), ModuleRef::Absolute(above))
        | (ModuleRef::Named(path), ModuleRef::Named(above)) => path.starts_with(above),
        (
            ModuleRef::Package { name, path },
            ModuleRef::Package {
                name: own,
                path: above,
            },
        ) => name == own && path.starts_with(above),
        (
            ModuleRef::Tree(_)
            | ModuleRef::Root(_)
            | ModuleRef::Absolute(_)
            | ModuleRef::Named(_)
            | ModuleRef::Package { .. },
            _,
        ) => false,
    }
}

/// What a path names in a package that no manifest lists, as the library of the language is; none when
/// several of its candidates could have led there.
fn in_library<'p>(path: &'p NamePath, gap: &Gap) -> Option<(&'p String, &'p Candidate)> {
    if gap.reason != GapReason::ExternalPackage {
        return None;
    }
    let mut stated = path.candidates.iter().filter_map(|one| match &one.module {
        ModuleRef::Package { name, .. } if gap.detail.as_ref() == Some(name) => Some((name, one)),
        ModuleRef::Package { .. }
        | ModuleRef::Tree(_)
        | ModuleRef::Root(_)
        | ModuleRef::Absolute(_)
        | ModuleRef::Named(_) => None,
    });
    let first = stated.next()?;
    let is_it =
        |(_, one): (&String, &Candidate)| one.module == first.1.module && one.name == first.1.name;
    stated.all(is_it).then_some(first)
}

/// From where a file has a name that leads nowhere: what it imports the name from, and each module that it
/// takes in as a whole and that may have the name unseen. Every other candidate says only where the file
/// itself stands.
fn sources<'c, R: GraphReader + ?Sized>(
    engine: &Engine<'_, R>,
    ((names, named), path): Written<'_, 'c>,
    wish: Wish,
) -> Result<Vec<Source<'c>>, EngineError> {
    let at = Spot {
        file: Arc::clone(names.file),
        site: named.site,
    };
    let is_stated = |one: &Candidate| one.ground == NameGround::Import;
    let mut sources = Vec::new();
    for candidate in &path.candidates {
        let may_give_it = is_stated(candidate)
            || (candidate.ground == NameGround::Glob
                && !path.candidates.iter().any(is_stated)
                && may_hold(engine, candidate, &at, wish)?);
        if may_give_it {
            sources.push(Source::of(candidate, &names.file.module));
        }
    }
    Ok(sources)
}

/// Whether a module that is taken in as a whole may have a name that was not found in it.
fn may_hold<R: GraphReader + ?Sized>(
    engine: &Engine<'_, R>,
    candidate: &Candidate,
    at: &Spot,
    wish: Wish,
) -> Result<bool, EngineError> {
    let sought = Sought {
        name: &candidate.name,
        wanted: match wish {
            Wish::Type => Wanted::Type,
            Wish::Other(wanted) => wanted,
        },
        across_languages: true,
        sees: Sees::ByGlob,
    };
    let followed = &mut Followed::default();
    let room = engine
        .question()
        .enter(&candidate.module, at, sought, followed)?;
    Ok(!room.surely_lacks_it() && !room.is_nowhere)
}

fn hangs_on(way: &Trail) -> HangsOn {
    (way.conditions.clone(), way.doubts().map(doubt).collect())
}

fn doubt(gap: Gap) -> Doubt {
    (gap.reason, gap.detail)
}
