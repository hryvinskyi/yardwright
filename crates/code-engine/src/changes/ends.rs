//! Whether a name that is reached by another path now leads to what it led to.
//!
//! A module moves, or one passes on what another has, and the imports follow. The code means what it did
//! then. Only what is certain counts: the same definitions on both sides under the same conditions and with
//! the same doubts, or the same name in the same module of a package that is not here.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::facts::{Condition, ModuleRef, NamePath};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Ecosystem, RelativePath};
use yw_code_model::reader::{DeclarationRow, FileId, GraphReader, ReferenceRow, SymbolId};

use super::names::{Named, Names, Path, Purpose};
use crate::delta::Delta;
use crate::engine::Engine;
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::lookups::go_on;
use crate::pairing::Pairing;
use crate::trail::{Leads, Trail};
use crate::wanted::Wanted;

/// Finds where the names of two states lead, each path of a module once.
pub(super) struct Ends<'c, 'r, R: GraphReader + ?Sized> {
    before: &'c Engine<'r, R>,
    after: &'c Engine<'r, R>,
    pairing: &'c Pairing,
    /// The files of the old state that are not as they were.
    changed: BTreeSet<&'c RelativePath>,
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
#[derive(PartialEq, Eq)]
struct End {
    /// The definitions, by what they are in the new state, with what the way to each hangs on.
    found: BTreeMap<SymbolId, (BTreeSet<Condition>, BTreeSet<Doubt>)>,
    outside: BTreeSet<(Ecosystem, String, Option<ModuleRef>, String)>,
    doubts: BTreeSet<Doubt>,
}

type Doubt = (GapReason, Option<String>);

impl<'c, 'r, R: GraphReader + ?Sized> Ends<'c, 'r, R> {
    pub fn between(
        (before, after): (&'c Engine<'r, R>, &'c Engine<'r, R>),
        pairing: &'c Pairing,
        delta: &'c Delta,
    ) -> Self {
        let changed = delta.files.iter().filter_map(|file| file.before.as_ref());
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
        let one = self.end_before(&lead(self.before, old, path.path, wishes.0)?)?;
        let is_one = match one {
            Some(one) => end_after(&lead(self.after, new, new_path.path, wishes.1)?) == Some(one),
            None => false,
        };
        if let Some(asked) = asked {
            self.known.borrow_mut().insert(asked, is_one);
        }
        Ok(is_one)
    }

    /// Where a path of the old state leads; none when that is nothing that the new state surely has.
    fn end_before(&self, leads: &Leads) -> Result<Option<End>, EngineError> {
        let mut found = BTreeMap::new();
        for lead in &leads.found {
            let Some(new) = self.counterpart(&lead.row)? else {
                return Ok(None);
            };
            found.insert(new, hangs_on(&lead.trail));
        }
        Ok(end(leads, found))
    }

    /// The definition of the new state that a definition of the old one is.
    fn counterpart(&self, row: &DeclarationRow) -> Result<Option<SymbolId>, EngineError> {
        if let Some((_, new)) = self.pairing.pairs.get(&row.id()) {
            return Ok(Some(new.id()));
        }
        if self.changed.contains(&row.file.path) {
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
    (names, named): (&Names<'_>, &Named<'_>),
    path: &NamePath,
    wish: Wish,
) -> Result<Leads, EngineError> {
    let at = Spot {
        file: Arc::clone(names.file),
        site: named.site,
    };
    match wish {
        Wish::Type => engine.question().type_named(path, &at, Wanted::Type),
        Wish::Other(wanted) => engine.question().lead(path, &at, wanted),
    }
}

fn end_after(leads: &Leads) -> Option<End> {
    let found = leads.found.iter();
    let found = found.map(|lead| (lead.row.id(), hangs_on(&lead.trail)));
    end(leads, found.collect())
}

/// Where a path leads whose definitions are these; none when it leads to no definition, or to a module, of
/// which nobody knows here what is meant by it.
fn end(
    leads: &Leads,
    found: BTreeMap<SymbolId, (BTreeSet<Condition>, BTreeSet<Doubt>)>,
) -> Option<End> {
    let mut outside = BTreeSet::new();
    let mut doubts = BTreeSet::new();
    for one in &leads.missing {
        match &one.outside {
            Some(to) => outside.insert((
                to.ecosystem.clone(),
                to.package.clone(),
                to.module.clone(),
                to.name.clone(),
            )),
            None => doubts.insert(doubt(one.gap.clone())),
        };
    }
    let is_there = !(found.is_empty() && outside.is_empty()) && leads.modules.is_empty();
    is_there.then_some(End {
        found,
        outside,
        doubts,
    })
}

fn hangs_on(way: &Trail) -> (BTreeSet<Condition>, BTreeSet<Doubt>) {
    (way.conditions.clone(), way.doubts().map(doubt).collect())
}

fn doubt(gap: Gap) -> Doubt {
    (gap.reason, gap.detail)
}
