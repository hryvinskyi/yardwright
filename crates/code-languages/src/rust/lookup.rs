//! Where a name leads, by what the file declares and imports.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use yw_code_model::facts::{Condition, ModuleRef, NameGround, NamePath};

use super::library::{PACKAGE, is_derived, is_in_prelude, is_package, macro_named};
use super::outline::{ItemKind, Outline, Space};
use super::written::{Written, is_type_name};
use crate::parts::limits::MOST_SEGMENTS;
use crate::parts::paths::NamePathBuilder;

/// How many scopes with names of their own, and how many imports, one name is followed through. What
/// lies further is not known.
const MOST_STEPS: usize = 64;

/// How many modules a scope may take in as a whole.
const MOST_GLOBS: usize = 32;

/// How many scopes are asked for one name in all.
const MOST_ASKED: usize = 1024;

/// Finds what names lead to.
pub(super) struct Lookup<'t, 'o> {
    outline: &'o Outline<'t>,
    /// What was found for the names that were looked for already.
    known: RefCell<Known<'t>>,
}

/// What was found for each name from each scope.
type Known<'t> = HashMap<(usize, &'t str, Space), Rc<Seen<'t>>>;

/// Every place that a name may lead to.
#[derive(Debug, Clone, Default)]
pub(super) struct Leads<'t> {
    /// None when the way was too long or left the file by one that is not known.
    pub(super) leads: Vec<Lead<'t>>,
}

#[derive(Debug, Clone)]
pub(super) struct Lead<'t> {
    pub(super) found: Found<'t>,
    ground: NameGround,
    rank: u8,
    conditions: Vec<Condition>,
}

#[derive(Debug, Clone)]
pub(super) enum Found<'t> {
    /// An item of this file.
    Item(usize),
    /// A variant of an enumeration of this file.
    Variant(usize, &'t str),
    /// Whatever has the name in this module.
    Elsewhere(ModuleRef, &'t str),
}

/// A name that is looked for from a place outward.
#[derive(Debug, Clone, Default)]
struct Seen<'t> {
    leads: Vec<Lead<'t>>,
    /// Whether a place that says the name itself was found, so that nothing further out counts.
    settled: bool,
    /// The rank of what lies further out.
    next: u8,
    lost: bool,
}

/// Something that names are looked for in.
#[derive(Debug, Clone)]
struct Spot {
    place: Place,
    ground: NameGround,
    rank: u8,
    conditions: Vec<Condition>,
}

#[derive(Debug, Clone)]
enum Place {
    /// A module of this file, by its scope.
    Inside(usize),
    /// A type of this file.
    Type(usize),
    At(ModuleRef),
}

/// One search, with what keeps it from going in a circle.
#[derive(Debug, Default)]
struct Search {
    /// The imports that are being followed, the innermost last.
    imports: Vec<usize>,
    /// The scopes that are being looked through as a whole.
    globs: Vec<usize>,
    asked: usize,
    lost: bool,
}

impl<'t, 'o> Lookup<'t, 'o> {
    pub(super) fn new(outline: &'o Outline<'t>) -> Self {
        Self {
            outline,
            known: RefCell::default(),
        }
    }

    pub(super) const fn outline(&self) -> &'o Outline<'t> {
        self.outline
    }

    /// Where a path leads that is used in a scope.
    pub(super) fn find(&self, path: &Written<'t>, space: Space, scope: usize) -> Leads<'t> {
        let names = path.names();
        if let ([name], false) = (names.as_slice(), path.absolute) {
            return self.find_name(name, space, scope);
        }
        let mut search = Search::default();
        let leads = self.follow(&mut search, &names, path.absolute, space, scope);
        Leads::of(leads, &search)
    }

    /// Where the path of an import leads.
    pub(super) fn find_import(&self, at: usize) -> Leads<'t> {
        let Some(import) = self.outline.imports.get(at) else {
            return Leads::default();
        };
        let Some(path) = &import.leaf.path else {
            return Leads::default();
        };
        let mut search = Search {
            imports: vec![at],
            ..Search::default()
        };
        let absolute = import.leaf.absolute;
        let leads = if import.leaf.everything {
            let spots = self.spots(&mut search, path, absolute, import.scope, true);
            let mut leads = Vec::new();
            for spot in spots {
                let found = Found::Elsewhere(self.module_of(&spot.place), "*");
                leads.push(spot.lead(found));
            }
            leads
        } else {
            self.follow(&mut search, path, absolute, Space::Any, import.scope)
        };
        Leads::of(leads, &search)
    }

    /// The name with its places as the facts tell it. Conditions that the place of the name stands
    /// under itself are left out.
    pub(super) fn path(&self, leads: &Leads<'t>, written: &str, under: &[Condition]) -> NamePath {
        let mut path = NamePathBuilder::new(written);
        let mut leads: Vec<&Lead<'t>> = leads.leads.iter().collect();
        leads.sort_by_key(|lead| lead.rank);
        for lead in leads {
            let Some((modules, name)) = self.stands(&lead.found) else {
                return NamePathBuilder::new(written).build();
            };
            let conditions: Vec<Condition> = lead
                .conditions
                .iter()
                .filter(|condition| !under.contains(condition))
                .cloned()
                .collect();
            let ground = if self.is_child_item(&lead.found) {
                // The file names it, and another one is it.
                ground_of_child(&modules)
            } else {
                lead.ground
            };
            for module in modules {
                path = path.candidate(ground, lead.rank, module, name, &conditions);
            }
        }
        path.build()
    }

    /// The type and the member that a name leads to when it leads to one, as an imported variant of
    /// an enumeration does.
    pub(super) fn member(&self, leads: &Leads<'t>) -> Option<(NamePath, &'t str)> {
        let [lead] = leads.leads.as_slice() else {
            return None;
        };
        match &lead.found {
            Found::Item(_) => None,
            Found::Variant(item, name) => {
                let own = Lead {
                    found: Found::Item(*item),
                    ..lead.clone()
                };
                let written = self.outline.items.get(*item)?.name;
                let leads = Leads { leads: vec![own] };
                Some((self.path(&leads, written, &[]), name))
            }
            Found::Elsewhere(module, name) => {
                let (above, own) = split(module)?;
                let path = NamePathBuilder::new(&own).candidate(
                    lead.ground,
                    lead.rank,
                    above,
                    &own,
                    &lead.conditions,
                );
                (lead.ground.is_explicit() && is_type_name(&own)).then(|| (path.build(), *name))
            }
        }
    }

    /// Whether a name leads to an item of a block that has a namesake in the file. No fact can say
    /// which of them is meant, since the place of a name is told by its module alone.
    pub(super) fn is_hidden(&self, leads: &Leads<'t>) -> bool {
        leads.leads.iter().any(|lead| match &lead.found {
            Found::Item(item) => self.has_namesake(*item),
            Found::Variant(..) | Found::Elsewhere(..) => false,
        })
    }

    /// Whether a name leads to a module that another file holds.
    pub(super) fn is_child(&self, leads: &Leads<'t>) -> bool {
        matches!(leads.leads.as_slice(), [lead] if self.is_child_item(&lead.found))
    }

    fn is_child_item(&self, found: &Found<'t>) -> bool {
        let Found::Item(item) = found else {
            return false;
        };
        let item = self.outline.items.get(*item);
        item.is_some_and(|item| matches!(item.kind, ItemKind::Child { .. }))
    }

    fn has_namesake(&self, item: usize) -> bool {
        let Some(item) = self.outline.items.get(item) else {
            return false;
        };
        let in_block = self
            .outline
            .scopes
            .get(item.scope)
            .is_some_and(|scope| !scope.is_module);
        in_block && self.outline.times.get(item.name).copied() > Some(1)
    }

    /// Whether a macro of this name can only be one that the language brings, or that of a module
    /// which the file takes in as a whole.
    pub(super) fn is_ambient_macro(&self, path: &Written<'t>, scope: usize) -> bool {
        let [name] = path.names()[..] else {
            return false;
        };
        let is_declared = self.outline.macros.contains_key(name);
        !is_declared && !self.outward(name, Space::Macro, scope).settled
    }

    /// Whether a path in a derive can only mean a macro of the library that does no more than fulfil the
    /// contract of its name. Whatever else has the name may be a macro too.
    pub(super) fn only_fulfils(&self, path: &[&'t str], scope: usize) -> bool {
        let parts = path.split(|token| *token == "::");
        // A part of more than one token is no name.
        let names: Option<Vec<&'t str>> = parts
            .map(|part| match part {
                [] => Some(""),
                [name] => Some(*name),
                [_, _, ..] => None,
            })
            .collect();
        let names = names.unwrap_or_default();
        let Some(name) = names.last().copied().filter(|name| is_derived(name)) else {
            return false;
        };
        let (leads, is_lost) = if names.len() == 1 {
            let seen = self.outward(name, Space::Any, scope);
            (seen.leads.clone(), seen.lost)
        } else {
            let mut search = Search::default();
            let leads = self.follow(&mut search, &names, false, Space::Any, scope);
            (leads, search.lost)
        };
        let is_of_the_library = |lead: &Lead<'t>| match &lead.found {
            Found::Elsewhere(ModuleRef::Package { name: package, .. }, own) => {
                package == PACKAGE && *own == name
            }
            Found::Elsewhere(..) | Found::Item(_) | Found::Variant(..) => false,
        };
        !is_lost && leads.iter().all(is_of_the_library)
    }

    /// The module of a scope.
    pub(super) fn module(&self, scope: usize) -> ModuleRef {
        let inside = self.outline.scopes.get(scope).map(|scope| &scope.path);
        let mut path = self.outline.place.module.clone();
        path.extend(inside.into_iter().flatten().map(|&part| part.to_owned()));
        ModuleRef::Tree(path)
    }

    /// The module above those of other files that a scope declares; each that it may be when the
    /// path of the file leaves that open.
    pub(super) fn above_children(&self, scope: usize) -> Vec<ModuleRef> {
        let inside = self.outline.scopes.get(scope).map(|scope| &scope.path);
        let inside: Vec<String> = inside
            .into_iter()
            .flatten()
            .map(|&part| part.to_owned())
            .collect();
        let above = self.outline.place.children.iter();
        above
            .map(|above| ModuleRef::Tree([above.as_slice(), &inside].concat()))
            .collect()
    }

    fn find_name(&self, name: &'t str, space: Space, scope: usize) -> Leads<'t> {
        if space == Space::Macro
            && let Some(item) = self.outline.macros.get(name)
        {
            return Leads {
                leads: vec![Lead::of(Found::Item(*item), NameGround::SameFile)],
            };
        }
        let seen = self.outward(name, space, scope);
        if seen.lost {
            return Leads::default();
        }
        let mut leads = seen.leads.clone();
        let ambient = |path: &[&str], rank| Lead {
            rank,
            ..Lead::of(Found::Elsewhere(package(path), name), NameGround::Ambient)
        };
        if space == Space::Macro && macro_named(name).is_some() {
            // An import of the name may be that of a function or of a module, and hides no macro then.
            let last = leads.iter().map(|lead| lead.rank).max();
            let behind = last.map_or(0, |last| last.saturating_add(1));
            leads.push(ambient(&[], behind.max(seen.next)));
        } else if !seen.settled && is_in_prelude(name, space) {
            leads.push(ambient(&["prelude", "v1"], seen.next));
        }
        if leads.is_empty() {
            // Only a macro could have declared it here.
            let own = Found::Elsewhere(self.module(scope), name);
            leads.push(Lead::of(own, NameGround::SameFile));
        }
        Leads { leads }
    }

    /// What the scopes from this one outward say of a name.
    fn outward(&self, name: &'t str, space: Space, scope: usize) -> Rc<Seen<'t>> {
        let key = (scope, name, space);
        if let Some(seen) = self.known.borrow().get(&key) {
            return Rc::clone(seen);
        }
        let mut search = Search::default();
        let mut seen = self.look(&mut search, name, space, scope, true);
        seen.lost |= search.lost;
        let seen = Rc::new(seen);
        self.known.borrow_mut().insert(key, Rc::clone(&seen));
        seen
    }

    fn look(
        &self,
        search: &mut Search,
        name: &'t str,
        space: Space,
        scope: usize,
        globs: bool,
    ) -> Seen<'t> {
        let mut seen = Seen::default();
        let mut next = Some(scope);
        let mut steps = 0;
        while let Some((at, scope)) = next.and_then(|at| Some((at, self.outline.scopes.get(at)?))) {
            if steps == MOST_STEPS {
                search.lost = true;
                break;
            }
            steps += 1;
            let found = self.members(search, at, name, space, globs);
            if !found.is_empty() {
                seen.settled = found.iter().any(|lead| lead.ground != NameGround::Glob);
                let rank = seen.next;
                seen.leads.extend(found.into_iter().map(|lead| Lead {
                    rank: lead.rank.saturating_add(rank),
                    ..lead
                }));
                if seen.settled {
                    break;
                }
                seen.next = seen.next.saturating_add(1);
            }
            next = scope.around.filter(|_| !scope.is_module);
        }
        seen
    }

    /// What one scope says of a name: what it declares and imports by name, or else what it takes in
    /// as a whole.
    fn members(
        &self,
        search: &mut Search,
        at: usize,
        name: &'t str,
        space: Space,
        globs: bool,
    ) -> Vec<Lead<'t>> {
        search.asked += 1;
        let Some(scope) = self.outline.scopes.get(at) else {
            return Vec::new();
        };
        if search.asked > MOST_ASKED {
            search.lost = true;
            return Vec::new();
        }
        let items = self.outline.items_in(at, name, space).into_iter();
        let mut leads: Vec<Lead<'t>> = items
            .map(|item| Lead::of(Found::Item(item), NameGround::SameFile))
            .collect();
        for import in scope.imports.get(name).into_iter().flatten() {
            leads.extend(self.follow_import(search, *import, space));
        }
        if leads.is_empty() && globs && !search.globs.contains(&at) {
            if scope.globs.len() > MOST_GLOBS || search.globs.len() == MOST_STEPS {
                search.lost = true;
                return leads;
            }
            search.globs.push(at);
            for glob in &scope.globs {
                leads.extend(self.through_glob(search, *glob, name, space));
            }
            search.globs.pop();
        }
        leads
    }

    fn follow_import(&self, search: &mut Search, at: usize, space: Space) -> Vec<Lead<'t>> {
        if search.imports.last() == Some(&at) {
            // `use post::post` does not name itself in its own path.
            return Vec::new();
        }
        let import = self.outline.imports.get(at);
        let path = import.and_then(|import| Some((import, import.leaf.path.as_ref()?)));
        let is_long = search.imports.len() == MOST_STEPS;
        let Some((import, path)) = path.filter(|_| !is_long && !search.imports.contains(&at))
        else {
            search.lost = true;
            return Vec::new();
        };
        search.imports.push(at);
        let mut leads = self.follow(search, path, import.leaf.absolute, space, import.scope);
        search.imports.pop();
        for lead in &mut leads {
            lead.conditions.extend(import.conditions.iter().cloned());
        }
        leads
    }

    fn through_glob(
        &self,
        search: &mut Search,
        at: usize,
        name: &'t str,
        space: Space,
    ) -> Vec<Lead<'t>> {
        let import = self.outline.imports.get(at);
        let Some((import, path)) = import.and_then(|own| Some((own, own.leaf.path.as_ref()?)))
        else {
            search.lost = true;
            return Vec::new();
        };
        let mut leads = Vec::new();
        for spot in self.spots(search, path, import.leaf.absolute, import.scope, false) {
            let mut found = match &spot.place {
                Place::Inside(scope) if search.globs.contains(scope) => Vec::new(),
                Place::Inside(scope) => self.members(search, *scope, name, space, true),
                Place::Type(item) => self
                    .variant(*item, name)
                    .filter(|_| space != Space::Macro)
                    .map(|found| Lead::of(found, NameGround::SameFile))
                    .into_iter()
                    .collect(),
                Place::At(module) => {
                    let found = Found::Elsewhere(module.clone(), name);
                    vec![Lead::of(found, NameGround::Glob)]
                }
            };
            for lead in &mut found {
                lead.conditions.extend(spot.conditions.iter().cloned());
                lead.conditions.extend(import.conditions.iter().cloned());
            }
            leads.extend(found);
        }
        leads
    }

    /// Where a path leads whose names all belong to modules but the last one.
    fn follow(
        &self,
        search: &mut Search,
        path: &[&'t str],
        absolute: bool,
        space: Space,
        scope: usize,
    ) -> Vec<Lead<'t>> {
        let Some((last, modules)) = path.split_last() else {
            return Vec::new();
        };
        if modules.is_empty() && !absolute {
            let seen = self.look(search, last, space, scope, true).in_import();
            let mut leads = seen.leads;
            if !seen.settled {
                let whole = Found::Elsewhere(ModuleRef::Absolute(Vec::new()), last);
                leads.push(Lead {
                    rank: seen.next,
                    ..Lead::of(whole, NameGround::Import)
                });
            }
            return leads;
        }
        let mut leads = Vec::new();
        for spot in self.spots(search, modules, absolute, scope, true) {
            leads.extend(self.in_spot(search, spot, last, space));
        }
        leads
    }

    /// What a name behind `::` leads to.
    fn in_spot(
        &self,
        search: &mut Search,
        spot: Spot,
        name: &'t str,
        space: Space,
    ) -> Vec<Lead<'t>> {
        match &spot.place {
            Place::Inside(scope) => {
                let mut found = self.members(search, *scope, name, space, true);
                if found.is_empty() {
                    let own = Found::Elsewhere(self.module(*scope), name);
                    found.push(Lead::of(own, NameGround::Import));
                }
                for lead in &mut found {
                    lead.rank = lead.rank.saturating_add(spot.rank);
                    lead.conditions.extend(spot.conditions.iter().cloned());
                }
                found
            }
            Place::Type(item) => {
                let variant = self.variant(*item, name);
                variant.map(|found| spot.lead(found)).into_iter().collect()
            }
            Place::At(module) => {
                let found = Found::Elsewhere(module.clone(), name);
                vec![spot.lead(found)]
            }
        }
    }

    /// What a path of modules and types leads to.
    fn spots(
        &self,
        search: &mut Search,
        path: &[&'t str],
        absolute: bool,
        scope: usize,
        globs: bool,
    ) -> Vec<Spot> {
        if path.len() > MOST_SEGMENTS {
            search.lost = true;
            return Vec::new();
        }
        let own = self.outline.scopes.get(scope).map_or(0, |own| own.module);
        let mut rest = path;
        let mut spots = if absolute {
            vec![Spot::of(Place::At(ModuleRef::Absolute(Vec::new())))]
        } else {
            let Some((first, others)) = path.split_first() else {
                return Vec::new();
            };
            rest = others;
            match *first {
                "crate" => vec![Spot::of(Place::At(ModuleRef::Root(Vec::new())))],
                "self" => vec![Spot::of(Place::Inside(own))],
                "super" => {
                    let mut place = self.above(&Place::Inside(own));
                    while let Some(("super", others)) =
                        rest.split_first().map(|(name, others)| (*name, others))
                    {
                        place = place.and_then(|place| self.above(&place));
                        rest = others;
                    }
                    place.map(Spot::of).into_iter().collect()
                }
                name => self.first(search, name, scope, globs),
            }
        };
        for name in rest {
            let mut next = Vec::new();
            for spot in spots {
                let leads = self.in_spot(search, spot, name, Space::Type);
                next.extend(self.places(search, leads));
            }
            spots = next;
        }
        spots
    }

    /// What the first name of a path leads to: something that is seen from here, or a package.
    fn first(&self, search: &mut Search, name: &'t str, scope: usize, globs: bool) -> Vec<Spot> {
        let is_new = search.imports.is_empty() && search.globs.is_empty() && globs;
        let seen = if is_new {
            let seen = self.outward(name, Space::Type, scope);
            search.lost |= seen.lost;
            Seen::clone(&seen)
        } else {
            self.look(search, name, Space::Type, scope, globs)
        };
        let seen = if search.imports.is_empty() {
            seen
        } else {
            seen.in_import()
        };
        let mut spots = self.places(search, seen.leads);
        if !seen.settled {
            let module = if is_package(name) {
                package(&[])
            } else {
                ModuleRef::Absolute(vec![name.to_owned()])
            };
            spots.push(Spot {
                rank: seen.next,
                ..Spot::of(Place::At(module))
            });
        }
        spots
    }

    fn places(&self, search: &mut Search, leads: Vec<Lead<'t>>) -> Vec<Spot> {
        let mut spots = Vec::new();
        for lead in leads {
            let ground = match lead.ground {
                NameGround::Glob => NameGround::Glob,
                NameGround::SameModule => NameGround::SameModule,
                NameGround::SameFile | NameGround::Import | NameGround::Ambient => {
                    NameGround::Import
                }
            };
            let spot = |place, ground| Spot {
                place,
                ground,
                rank: lead.rank,
                conditions: lead.conditions.clone(),
            };
            let place = match &lead.found {
                Found::Item(item) => {
                    if let Some(files) = self.files_of(*item) {
                        let ground = match ground {
                            NameGround::Glob => NameGround::Glob,
                            NameGround::SameFile
                            | NameGround::Import
                            | NameGround::SameModule
                            | NameGround::Ambient => ground_of_child(&files),
                        };
                        spots.extend(files.into_iter().map(|own| spot(Place::At(own), ground)));
                        continue;
                    }
                    self.place(*item)
                }
                Found::Variant(..) => None,
                Found::Elsewhere(module, name) => Some(Place::At(within(module, name))),
            };
            match place {
                Some(place) => spots.push(spot(place, ground)),
                None => search.lost = true,
            }
        }
        spots
    }

    /// The modules that a module in another file may be; none for any other item.
    fn files_of(&self, item: usize) -> Option<Vec<ModuleRef>> {
        let own = self.outline.items.get(item)?;
        match own.kind {
            ItemKind::Child { moved: false } => {
                let above = self.above_children(own.scope).into_iter();
                Some(above.map(|above| within(&above, own.name)).collect())
            }
            ItemKind::Child { moved: true }
            | ItemKind::Inside(_)
            | ItemKind::Struct(_)
            | ItemKind::Enum(_)
            | ItemKind::Trait
            | ItemKind::Alias
            | ItemKind::Function
            | ItemKind::Constant(_)
            | ItemKind::Macro => None,
        }
    }

    /// The module of this file or the type that an item is.
    fn place(&self, item: usize) -> Option<Place> {
        let own = self.outline.items.get(item)?;
        match own.kind {
            ItemKind::Inside(scope) => Some(Place::Inside(scope)),
            ItemKind::Child { .. }
            | ItemKind::Function
            | ItemKind::Constant(_)
            | ItemKind::Macro => None,
            ItemKind::Struct(_) | ItemKind::Enum(_) | ItemKind::Trait | ItemKind::Alias => {
                Some(Place::Type(item))
            }
        }
    }

    fn above(&self, place: &Place) -> Option<Place> {
        match place {
            Place::Inside(scope) => {
                let around = self.outline.scopes.get(*scope)?.around;
                match around.and_then(|around| self.outline.scopes.get(around)) {
                    Some(around) => Some(Place::Inside(around.module)),
                    None => Some(Place::At(ModuleRef::Tree(self.outline.place.above()?))),
                }
            }
            Place::Type(_) => None,
            Place::At(ModuleRef::Tree(path)) => {
                let (_, above) = path.split_last()?;
                Some(Place::At(ModuleRef::Tree(above.to_vec())))
            }
            Place::At(_) => None,
        }
    }

    fn variant(&self, item: usize, name: &str) -> Option<Found<'t>> {
        match &self.outline.items.get(item)?.kind {
            ItemKind::Enum(variants) => variants.get(name).map(|own| Found::Variant(item, own)),
            ItemKind::Inside(_)
            | ItemKind::Child { .. }
            | ItemKind::Struct(_)
            | ItemKind::Trait
            | ItemKind::Alias
            | ItemKind::Function
            | ItemKind::Constant(_)
            | ItemKind::Macro => None,
        }
    }

    fn module_of(&self, place: &Place) -> ModuleRef {
        match place {
            Place::Inside(scope) => self.module(*scope),
            Place::Type(item) => match self.outline.items.get(*item) {
                Some(own) => within(&self.module(own.scope), own.name),
                None => self.module(0),
            },
            Place::At(module) => module.clone(),
        }
    }

    /// The module, or each that it may be, and the name under which something that was found is told;
    /// none when no fact can tell it.
    fn stands(&self, found: &Found<'t>) -> Option<(Vec<ModuleRef>, &'t str)> {
        match found {
            Found::Item(item) if self.has_namesake(*item) => None,
            Found::Item(item) => {
                let own = self.outline.items.get(*item)?;
                let modules = match own.kind {
                    ItemKind::Child { moved: true } => return None,
                    ItemKind::Child { moved: false } => self.above_children(own.scope),
                    ItemKind::Inside(_)
                    | ItemKind::Struct(_)
                    | ItemKind::Enum(_)
                    | ItemKind::Trait
                    | ItemKind::Alias
                    | ItemKind::Function
                    | ItemKind::Constant(_)
                    | ItemKind::Macro => vec![self.module(own.scope)],
                };
                Some((modules, own.name))
            }
            Found::Variant(item, name) => Some((vec![self.module_of(&Place::Type(*item))], *name)),
            Found::Elsewhere(module, name) => Some((vec![module.clone()], *name)),
        }
    }
}

/// How it is known where a module in another file stands. Of several places only one has to hold it,
/// and that nothing is at another one leaves no doubt.
const fn ground_of_child(modules: &[ModuleRef]) -> NameGround {
    match modules {
        [_] => NameGround::Import,
        _ => NameGround::SameModule,
    }
}

impl Seen<'_> {
    /// The same for a name that begins the path of an import. There a package comes before what a
    /// scope takes in as a whole: the compiler refuses a name that both have.
    fn in_import(mut self) -> Self {
        if !self.settled {
            for lead in &mut self.leads {
                lead.rank = lead.rank.saturating_add(1);
            }
            self.next = 0;
        }
        self
    }
}

impl<'t> Leads<'t> {
    fn of(leads: Vec<Lead<'t>>, search: &Search) -> Self {
        Self {
            leads: if search.lost { Vec::new() } else { leads },
        }
    }

    /// The name that something has in the module it is imported from.
    pub(super) fn imported_name(&self) -> Option<&'t str> {
        self.leads.iter().find_map(|lead| match lead.found {
            // Without an import this is a name that was not found.
            Found::Elsewhere(_, name) if lead.ground != NameGround::SameFile => Some(name),
            Found::Elsewhere(..) | Found::Item(_) | Found::Variant(..) => None,
        })
    }

    /// The item of this file that the name leads to, when it can lead nowhere else.
    pub(super) fn item(&self) -> Option<usize> {
        match self.leads.as_slice() {
            [
                Lead {
                    found: Found::Item(item),
                    ..
                },
            ] => Some(*item),
            _ => None,
        }
    }
}

impl<'t> Lead<'t> {
    const fn of(found: Found<'t>, ground: NameGround) -> Self {
        Self {
            found,
            ground,
            rank: 0,
            conditions: Vec::new(),
        }
    }
}

impl Spot {
    const fn of(place: Place) -> Self {
        Self {
            place,
            ground: NameGround::Import,
            rank: 0,
            conditions: Vec::new(),
        }
    }

    /// Something that was found in it.
    fn lead<'t>(&self, found: Found<'t>) -> Lead<'t> {
        Lead {
            found,
            ground: self.ground,
            rank: self.rank,
            conditions: self.conditions.clone(),
        }
    }
}

fn package(path: &[&str]) -> ModuleRef {
    ModuleRef::Package {
        name: PACKAGE.to_owned(),
        path: path.iter().map(|&part| part.to_owned()).collect(),
    }
}

/// A module inside a module.
pub(super) fn within(module: &ModuleRef, name: &str) -> ModuleRef {
    let mut module = module.clone();
    segments(&mut module).push(name.to_owned());
    module
}

/// A module without its last segment, and that segment.
fn split(module: &ModuleRef) -> Option<(ModuleRef, String)> {
    let mut above = module.clone();
    let own = segments(&mut above).pop()?;
    Some((above, own))
}

const fn segments(module: &mut ModuleRef) -> &mut Vec<String> {
    match module {
        ModuleRef::Tree(path)
        | ModuleRef::Root(path)
        | ModuleRef::Absolute(path)
        | ModuleRef::Named(path)
        | ModuleRef::Package { path, .. } => path,
    }
}
