//! What a module passes on: names, whole modules, and everything of another one.

use std::cmp::Reverse;
use std::sync::Arc;

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::{
    Candidate, DeclarationKind, FileModule, Import, LocalId, ModuleRef, NamePath, Skeleton,
    Visibility,
};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::Language;
use yw_code_model::place::Span;
use yw_code_model::reader::{DeclarationRow, GraphReader};
use yw_code_model::terms::{Origin, Term, TermKind};

use crate::entering::whole_module;
use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::inside::{innermost, innermost_module, with_own_name};
use crate::modules::{
    Followed, ITSELF, LeftOut, Passage, Room, Sees, Sought, declared_here, is_within,
    offers_by_code, segments,
};
use crate::packages::joined;
use crate::shadows::{Member, Side};
use crate::trail::{Lead, Leads, Missing, Trail};
use crate::values::DeclaredType;
use crate::wanted::{Wanted, is_type};

/// How many modules may pass a name on, each to the next one.
const MOST_PASSED_ON: u32 = 32;

/// A module, as it is asked for what it has under a name.
#[derive(Clone, Copy)]
pub(crate) struct Holder<'h> {
    pub module: &'h FileModule,
    pub passages: &'h [Passage],
    /// The place that asks for the name.
    pub at: &'h Spot,
    /// Why the module may declare more than is known.
    pub hides: Option<&'h Gap>,
    pub left_out: LeftOut,
}

/// The imports of a module that may give a name: those that name it, and those that take in
/// everything of another module.
#[derive(Default)]
struct Passing<'p> {
    named: Vec<(&'p Passage, Import)>,
    everything: Vec<(&'p Passage, Import)>,
}

/// What a file binds a name to by itself.
struct Bound {
    /// Where in the file.
    start: u32,
    /// Whether a function of the file binds it, which may run at any time or never, and so also
    /// behind everything that stands further down.
    is_by_function: bool,
    is_conditional: bool,
    leads: Leads,
}

impl Bound {
    fn by_declaration(row: &Arc<DeclarationRow>, is_by_function: bool) -> Self {
        Self {
            start: row.declaration.site.span.start,
            is_by_function,
            is_conditional: is_by_function || !row.declaration.conditions.is_empty(),
            leads: Leads {
                found: vec![declared_here(Arc::clone(row))],
                ..Leads::default()
            },
        }
    }
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// What a module that offers no declaration of a name passes on under it, or else keeps to
    /// itself. What is named stands before a module inside this one, and that before what comes in
    /// with everything of another one. To a place that sees what the module keeps, that is named too.
    pub fn passed_on(
        &self,
        holder: Holder<'_>,
        kept: Vec<Arc<DeclarationRow>>,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Leads, EngineError> {
        let sees_everything = sought.sees == Sees::Everything;
        let (mut offers, mut takes_in) = (Passing::default(), Passing::default());
        for passage in holder.passages {
            for import in self.imports_of(passage)? {
                let is_offered = import.exported || sees_everything;
                // A namespace is joined from many files, and what one of them imports is its own.
                if !import.exported && matches!(holder.module, FileModule::Named(_)) {
                    continue;
                }
                let passing = if is_offered {
                    &mut offers
                } else {
                    &mut takes_in
                };
                if import.name.as_deref() == Some(sought.name) {
                    passing.named.push((passage, import));
                } else if takes_all(&import) && gives(passage, sought.name) {
                    passing.everything.push((passage, import));
                }
            }
        }

        let mut leads = Leads::default();
        for (passage, import) in &offers.named {
            // One text may pass a module on as a whole and by its default, which it need not have.
            let is_beside_the_whole = !import.everything
                && offers.named.iter().any(|(other, whole)| {
                    whole.everything
                        && other.file.id == passage.file.id
                        && whole.site == import.site
                });
            if is_beside_the_whole
                && self.surely_leads_nowhere(passage, import, sought, followed)?
            {
                continue;
            }
            leads.join(self.through(passage, import, sought, followed)?);
        }
        if !leads.is_silent() {
            return Ok(leads);
        }
        leads.modules = self.module_inside(holder.module, holder.at, sought, &[holder.left_out])?;
        if !leads.is_silent() {
            return Ok(leads);
        }
        let sees_kept = sought.sees == Sees::OfferedFirst;
        if sees_kept {
            leads.found = kept.into_iter().map(declared_here).collect();
            for (passage, import) in &takes_in.named {
                leads.join(self.through(passage, import, sought, followed)?);
            }
            if !leads.is_silent() {
                return Ok(leads);
            }
        }
        leads = self.through_all(&offers.everything, holder, sought, followed)?;
        if leads.leads_nowhere() && sees_kept {
            leads.join(self.through_all(&takes_in.everything, holder, sought, followed)?);
        }
        Ok(leads)
    }

    /// Whether it is known that every module an import may take its name from is there and lacks it.
    fn surely_leads_nowhere(
        &self,
        passage: &Passage,
        import: &Import,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<bool, EngineError> {
        let at = passage.spot(import);
        for candidate in &import.path.candidates {
            let named = Sought {
                name: &candidate.name,
                wanted: sought.wanted,
                across_languages: true,
                sees: Sees::OfferedFirst,
            };
            let room = deeper(followed, |followed| {
                self.enter(&candidate.module, &at, named, followed)
            });
            if !room.transpose()?.is_some_and(|room| room.surely_lacks_it()) {
                return Ok(false);
            }
        }
        Ok(!import.path.candidates.is_empty())
    }

    /// What a module of Python has under a name. It is one table of names, in which everything that
    /// is taken in replaces what stood there before; so the last of those imports that has the name
    /// gives it, and what the module binds itself counts where none behind it does. What it binds
    /// under a condition only may leave the name to an import before it. A module inside this one takes
    /// the name whenever it is loaded, so that it may have it beside what is taken in. Only what comes
    /// out of that very module, or out of one inside it, is taken after it was loaded.
    pub fn bound_last(
        &self,
        holder: Holder<'_>,
        offered: Vec<Arc<DeclarationRow>>,
        kept: Vec<Arc<DeclarationRow>>,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Leads, EngineError> {
        let sees_kept = match sought.sees {
            Sees::Everything | Sees::OfferedFirst => true,
            Sees::OfferedOnly | Sees::Offered | Sees::ByGlob => false,
        };
        let kept = kept.into_iter().filter(|_| sees_kept);
        let declared: Vec<_> = offered.into_iter().chain(kept).collect();
        let mut tables = Vec::new();
        for passage in holder.passages {
            let here = declared.iter().filter(|row| row.file.id == passage.file.id);
            let skeleton = self.lookups.skeleton(&passage.file)?;
            let is_by_function = |span: Span, own: Option<LocalId>| {
                let skeleton = skeleton.as_deref();
                skeleton.is_some_and(|skeleton| is_in_function(skeleton, span, own))
            };
            let mut own: Vec<Bound> = here
                .map(|row| {
                    let (span, own) = (row.declaration.site.span, row.declaration.id);
                    Bound::by_declaration(row, is_by_function(span, Some(own)))
                })
                .collect();
            let imports = self.imports_of(passage)?;
            let is_seen = |import: &Import| import.exported || sees_kept;
            for import in imports.iter().filter(|import| is_seen(import)) {
                if import.name.as_deref() == Some(sought.name) {
                    let is_by_function = is_by_function(import.site.span, None);
                    let mut leads = self.through(passage, import, sought, followed)?;
                    for missing in &mut leads.missing {
                        missing.is_bound = true;
                    }
                    own.push(Bound {
                        start: import.site.span.start,
                        is_by_function,
                        is_conditional: is_by_function || !import.conditions.is_empty(),
                        leads,
                    });
                }
            }
            let always = own.iter().filter(|bound| !bound.is_conditional);
            let last = always.map(|bound| bound.start).max();
            let counts = |import: &Import| {
                // A list of the names that others get says nothing of what gives them.
                (is_seen(import) || !own.is_empty())
                    && last.is_none_or(|last| import.site.span.start > last)
            };
            let mut all: Vec<_> = imports
                .iter()
                .filter(|import| takes_all(import) && counts(import))
                .cloned()
                .collect();
            all.sort_by_key(|import| Reverse(import.site.span.start));
            tables.push((passage, own, all));
        }
        let mut own = tables.iter().flat_map(|(_, own, _)| own);
        let is_unbound = own.all(|bound| bound.leads.is_silent());
        let mut leads = Leads::default();
        for (passage, own, all) in tables {
            leads.join(self.taken_in_beside(passage, own, &all, holder, sought, followed)?);
        }
        let inside = joined(holder.module, &[sought.name.to_owned()]);
        let is_of_it = |module: &FileModule| is_within(module, &inside, segments(&inside).len());
        let is_out_of_it = is_sure(&leads)
            && leads
                .found
                .iter()
                .all(|lead| is_of_it(&lead.row.file.module))
            && leads.modules.iter().all(|lead| is_of_it(&lead.module));
        if is_unbound && !is_out_of_it {
            let modules =
                self.module_inside(holder.module, holder.at, sought, &[holder.left_out])?;
            leads
                .modules
                .retain(|lead| modules.iter().all(|own| own.module != lead.module));
            // That a module which is not here may have the name too does not count against this one.
            if leads.leads_nowhere() && !modules.is_empty() {
                leads.missing.retain(|missing| missing.is_bound);
            }
            leads.modules.extend(modules);
        }
        Ok(leads)
    }

    /// Where a name leads in a file that binds it itself, and in which the imports of everything of
    /// a module, the last one first, may give it instead.
    fn taken_in_beside(
        &self,
        passage: &Passage,
        own: Vec<Bound>,
        all: &[Import],
        holder: Holder<'_>,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Leads, EngineError> {
        let mut leads = Leads::default();
        let mut settled = None;
        for import in all {
            let taken = self.through_everything(passage, import, sought, followed)?;
            let is_settled = is_sure(&taken);
            leads.join(taken);
            if is_settled {
                settled = Some(import.site.span.start);
                break;
            }
        }
        // What the module may bind unseen could stand behind what it takes in.
        if let Some(gap) = holder.hides
            && !leads.leads_nowhere()
        {
            leads.missing.push(Missing::of(gap.clone()));
        }
        let is_replaced = |bound: &Bound| {
            !bound.is_by_function && settled.is_some_and(|settled| bound.start < settled)
        };
        // Where a declaration of the file gets another value is not stated, and it may be behind the
        // import that replaces it.
        let replaced = own.iter().filter(|bound| is_replaced(bound));
        let replaced = replaced.flat_map(|bound| &bound.leads.found);
        for own in replaced.filter(|own| own.row.file.id == passage.file.id) {
            for trail in leads.trails_mut() {
                trail.by_name_of(&own.row);
            }
        }
        for mut bound in own {
            if is_replaced(&bound) {
                // Modules that take in each other hand a name back, and the way straight to it is
                // kept.
                let is_it = |own: &Lead| leads.found.iter().any(|one| one.row.id() == own.row.id());
                bound.leads.found.retain(is_it);
                bound.leads.missing.clear();
                bound.leads.modules.clear();
            }
            leads.join(bound.leads);
        }
        Ok(leads)
    }

    /// Where a name leads that has to be behind the last segment of a path that is no module
    /// itself: the segment may name a module that is passed on there, or a type.
    pub fn behind_holder(
        &self,
        module: &FileModule,
        at: &Spot,
        sought: Sought<'_>,
        left_out: LeftOut,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        let mut room = Room::default();
        let FileModule::Tree(path) = module else {
            return Ok(room);
        };
        let Some((name, above)) = path.split_last() else {
            return Ok(room);
        };
        let above = FileModule::Tree(above.to_vec());
        let holder = Sought {
            name,
            wanted: Wanted::Holder,
            sees: Sees::OfferedFirst,
            ..sought
        };
        let found = deeper(followed, |followed| {
            self.look_in_without(&above, at, holder, &[left_out], followed)
        });
        let Some(found) = found else {
            room.leads = too_far(at, name);
            return Ok(room);
        };
        let found = found?;
        if found.leads.is_silent() {
            // In Rust a module is there only where the one above it says so.
            room.is_nowhere = at.file.language == Language::rust()
                && (found.is_nowhere
                    || (found.is_there && !self.says_it_holds(&above, module, at)?));
            room.hides = found.hides;
            return Ok(room);
        }
        self.behind(found.leads, at, sought, followed)
    }

    /// Where a name leads that is taken of whatever other names lead to.
    pub fn behind(
        &self,
        holders: Leads,
        at: &Spot,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        let mut room = Room::default();
        let holders = holders.in_doubt(at);
        for lead in holders.modules {
            let inside = self.look_in_led_to(&lead.module, at, sought, followed)?;
            room.is_there |= inside.is_there;
            room.hides = room.hides.or(inside.hides);
            room.leads.join(inside.leads.behind(&lead.trail));
        }
        // A type is no module that could be taken as a whole.
        let types = holders.found.into_iter();
        for lead in types.filter(|_| sought.name != ITSELF) {
            room.is_there = true;
            let leads = match sought.sees {
                Sees::ByGlob | Sees::Offered => self.values_of(&lead.row, sought)?,
                Sees::Everything | Sees::OfferedFirst | Sees::OfferedOnly => {
                    self.taken_of(&lead.row, sought, at)?
                }
            };
            room.leads.join(leads.behind(&lead.trail));
        }
        let missing = holders.missing.into_iter();
        let missing = missing.map(|one| one.with_member(sought.name));
        room.leads.missing.extend(missing);
        Ok(room)
    }

    /// Where a name leads that is taken of a declaration. In TypeScript a namespace of the same file
    /// may have the name of the declaration, and of the two it is the namespace that holds types.
    fn taken_of(
        &self,
        row: &Arc<DeclarationRow>,
        sought: Sought<'_>,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        if offers_by_code(&row.file.language) && may_be_a_type(sought.wanted) {
            let beside = self.in_namesake(row, sought, at)?;
            if !beside.is_silent() {
                return Ok(beside);
            }
        }
        let of = DeclaredType::bare(Arc::clone(row));
        let nearest = self.deeper(|| self.nearest_of(&of, member_of(sought, Side::Class), at));
        nearest.unwrap_or_else(|| Ok(too_far(at, sought.name)))
    }

    /// What the namespaces that stand beside a declaration under its own name offer.
    fn in_namesake(
        &self,
        row: &DeclarationRow,
        sought: Sought<'_>,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        let inside = with_own_name(&row.declaration.module, &row.declaration.name);
        let named = self.lookups.named(sought.name, |one| {
            one.file.id == row.file.id
                && one.declaration.container.is_none()
                && one.declaration.module == inside
                && one.declaration.visibility != Visibility::Private
                && sought.wanted.means(&one.declaration)
        })?;
        let gap = || at.gap(GapReason::SeveralTargets, Some(sought.name.to_owned()));
        Ok(Leads {
            found: named.rows.into_iter().map(declared_here).collect(),
            missing: named.cut.then(gap).map(Missing::of).into_iter().collect(),
            ..Leads::default()
        })
    }

    /// Where a type leads that TypeScript takes of a name, or of a member of one. That name means the
    /// declaration itself, whatever value it has. None where something else stands before the type.
    pub fn type_behind(
        &self,
        receiver: &Term,
        (name, wanted): (&str, Wanted),
        at: &Spot,
    ) -> Result<Option<Leads>, EngineError> {
        let Some(holders) = self.holders_named(receiver, at)? else {
            return Ok(None);
        };
        let mut leads = self.behind_names(holders, (name, wanted), at)?;
        for lead in &mut leads.found {
            let step = self.step(at, StepKind::Member, Some(&lead.row), Origin::Declared);
            lead.trail.steps.push(step);
        }
        leads.merge();
        Ok(Some(leads))
    }

    /// The declarations and the modules that an expression names; none for any other expression.
    fn holders_named(&self, named: &Term, at: &Spot) -> Result<Option<Leads>, EngineError> {
        let mut leads = if let Some(path) = named_by(named) {
            self.lead(path, at, Wanted::Anything)?
        } else if let TermKind::Member { receiver, name } = &named.kind
            && let Some(holders) = self.holders_named(receiver, at)?
        {
            self.behind_names(holders, (name, Wanted::Anything), at)?
        } else {
            return Ok(None);
        };
        leads.found = one_of_each_name(leads.found);
        Ok(Some(leads))
    }

    fn behind_names(
        &self,
        holders: Leads,
        (name, wanted): (&str, Wanted),
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        let sought = Sought {
            name,
            wanted,
            across_languages: true,
            sees: Sees::OfferedFirst,
        };
        let room = self.behind(holders, at, sought, &mut Followed::default())?;
        Ok(if room.leads.is_silent() {
            Leads::lacking(room.lacking(at, name))
        } else {
            room.leads
        })
    }

    /// What a glob brings in of a type: the values of an enumeration.
    fn values_of(&self, row: &DeclarationRow, sought: Sought<'_>) -> Result<Leads, EngineError> {
        let members = self.members_named(row, member_of(sought, Side::Object))?;
        let values = members
            .into_iter()
            .filter(|member| member.declaration.kind == DeclarationKind::Variant);
        Ok(Leads {
            found: values.map(declared_here).collect(),
            ..Leads::default()
        })
    }

    /// The imports of a passage. What is offered to others is of the module, wherever it stands
    /// there, and any other one inside a function is of that function only. In Rust that is so of
    /// all of them.
    fn imports_of(&self, passage: &Passage) -> Result<Vec<Import>, EngineError> {
        let imports = self.lookups.imports(&passage.file)?;
        if imports.is_empty() {
            return Ok(Vec::new());
        }
        let Some(skeleton) = self.lookups.skeleton(&passage.file)? else {
            return Ok(Vec::new());
        };
        Ok(imports
            .iter()
            .filter(|import| {
                let span = import.site.span;
                let is_of_the_module = import.exported && passage.file.language != Language::rust();
                let holder = if is_of_the_module {
                    innermost_module(&skeleton, span)
                } else {
                    innermost(&skeleton, span)
                };
                holder == passage.inner
            })
            .cloned()
            .collect())
    }

    /// Where an import leads that gives the name.
    fn through(
        &self,
        passage: &Passage,
        import: &Import,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Leads, EngineError> {
        let at = passage.spot(import);
        let leads = deeper(followed, |followed| {
            if import.everything {
                self.whole(import, &at, followed)
            } else {
                self.lead_on(&import.path, &at, sought.wanted, followed)
            }
        });
        let Some(leads) = leads else {
            return Ok(too_far(&at, sought.name));
        };
        Ok(self.behind_import(passage, import, leads?))
    }

    /// The module of which an import takes everything under one name. It is no declaration, whatever
    /// else has the name of the module.
    pub fn whole(
        &self,
        import: &Import,
        at: &Spot,
        followed: &mut Followed,
    ) -> Result<Leads, EngineError> {
        let sought = Sought {
            name: ITSELF,
            wanted: Wanted::Holder,
            across_languages: true,
            sees: Sees::OfferedFirst,
        };
        let room = self.enter_first(import, at, sought, followed)?;
        if room.leads.is_silent() {
            return Ok(Leads::lacking(room.lacking(at, &import.path.written)));
        }
        Ok(room.leads)
    }

    /// Looks for a name in the first module that is there of those an import may take everything of.
    fn enter_first(
        &self,
        import: &Import,
        at: &Spot,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        let mut candidates: Vec<&Candidate> = import.path.candidates.iter().collect();
        candidates.sort_by_key(|candidate| candidate.rank);
        let mut room = Room::default();
        for candidate in candidates {
            room = self.enter(&whole_module(candidate), at, sought, followed)?;
            if room.is_there || !room.leads.is_silent() {
                break;
            }
        }
        Ok(room)
    }

    /// Where the name leads through imports that take in everything of a module. Whatever the
    /// module may declare unseen would stand before it.
    fn through_all(
        &self,
        imports: &[(&Passage, Import)],
        holder: Holder<'_>,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Leads, EngineError> {
        let mut leads = Leads::default();
        for (passage, import) in imports {
            leads.join(self.through_everything(passage, import, sought, followed)?);
        }
        if let Some(gap) = holder.hides
            && !leads.leads_nowhere()
        {
            leads.missing.push(Missing::of(gap.clone()));
        }
        Ok(leads)
    }

    fn through_everything(
        &self,
        passage: &Passage,
        import: &Import,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Leads, EngineError> {
        let at = passage.spot(import);
        let is_seen_from_outside = import.exported && sought.sees != Sees::Everything;
        let inside = Sought {
            sees: if is_seen_from_outside {
                Sees::Offered
            } else {
                Sees::ByGlob
            },
            across_languages: true,
            ..sought
        };
        let entered = deeper(followed, |followed| {
            self.enter_first(import, &at, inside, followed)
        });
        let Some(room) = entered else {
            return Ok(too_far(&at, sought.name));
        };
        let mut room = room?;
        if room.leads.is_silent() && !room.surely_lacks_it() {
            return Ok(Leads::lacking(room.lacking(&at, sought.name)));
        }
        self.by_glob(&mut room.leads, &at)?;
        Ok(self.behind_import(passage, import, room.leads))
    }

    fn behind_import(&self, passage: &Passage, import: &Import, mut leads: Leads) -> Leads {
        let at = passage.spot(import);
        let before = |to: Option<&DeclarationRow>, trail: &mut Trail| {
            let mut way = Trail::of(self.step(&at, StepKind::Reexport, to, Origin::Declared));
            way.through_file(&passage.file);
            way.conditions.extend(passage.conditions.iter().cloned());
            way.conditions.extend(import.conditions.iter().cloned());
            let mut rest = std::mem::take(trail);
            // That the module imports the name and that it passes it on is stated by one text.
            if rest.steps.first().map(|step| step.what) == Some(StepKind::Import) {
                rest.steps.remove(0);
            }
            *trail = way.then(rest);
        };
        for lead in &mut leads.found {
            before(Some(&lead.row), &mut lead.trail);
        }
        for lead in &mut leads.modules {
            before(None, &mut lead.trail);
        }
        leads
    }

    /// Where a name leads that a glob of the file brings in. A path may begin with a module of
    /// which only the glob says that it is there, and then that one is asked for it.
    pub fn brought_in(
        &self,
        candidate: &Candidate,
        at: &Spot,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Leads, EngineError> {
        let mut rooms = Vec::new();
        for import in self.lookups.imports(&at.file)?.iter() {
            if !takes_all(import) {
                continue;
            }
            for all_of in &import.path.candidates {
                let module = whole_module(all_of);
                let Some((first, rest)) = below(&module, &candidate.module) else {
                    continue;
                };
                rooms.push(self.behind_glob(&module, (first, rest), at, sought, followed)?);
            }
        }
        if rooms.is_empty() {
            rooms.push(self.enter(&candidate.module, at, sought, followed)?);
        }
        let mut leads = Leads::default();
        for room in rooms {
            if room.leads.is_silent() && !room.surely_lacks_it() {
                leads.missing.push(room.lacking(at, sought.name));
            }
            leads.join(room.leads);
        }
        leads.merge();
        self.by_glob(&mut leads, at)?;
        Ok(leads)
    }

    /// Looks for a name in a module below the one of which a glob takes everything.
    fn behind_glob(
        &self,
        all_of: &ModuleRef,
        (first, rest): (&String, &[String]),
        at: &Spot,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        let holder = Sought {
            name: first,
            wanted: Wanted::Holder,
            ..sought
        };
        let mut found = self.enter(all_of, at, holder, followed)?;
        if found.leads.is_silent() {
            return Ok(found);
        }
        let deeper_ones = rest.iter().map(|name| (name.as_str(), Wanted::Holder));
        for (name, wanted) in deeper_ones.chain([(sought.name, sought.wanted)]) {
            let next = Sought {
                name,
                wanted,
                sees: Sees::OfferedFirst,
                ..sought
            };
            found = self.behind(found.leads, at, next, followed)?;
            if found.leads.is_silent() {
                return Ok(Room {
                    is_there: false,
                    ..found
                });
            }
        }
        Ok(found)
    }
}

impl Passage {
    fn spot(&self, import: &Import) -> Spot {
        Spot {
            file: Arc::clone(&self.file),
            site: import.site,
        }
    }
}

/// Whether a place runs only when a function of the file is called; `own` is what stands there, which
/// may be a function itself.
fn is_in_function(skeleton: &Skeleton, span: Span, own: Option<LocalId>) -> bool {
    let mut declarations = skeleton.declarations.iter();
    declarations.any(|one| one.kind.is_function() && Some(one.id) != own && one.extent.holds(span))
}

/// Whether what is looked for can be a type, or something that holds one.
const fn may_be_a_type(wanted: Wanted) -> bool {
    match wanted {
        Wanted::Type | Wanted::Holder | Wanted::Anything => true,
        Wanted::Called | Wanted::CalledMember | Wanted::Field | Wanted::Value | Wanted::Macro => {
            false
        }
    }
}

/// The name by which an expression stands for a declaration; none for any other expression.
fn named_by(term: &Term) -> Option<&NamePath> {
    if let TermKind::ValueOf(path) = &term.kind {
        Some(path)
    } else if let TermKind::Class(of) = &term.kind
        && let TermKind::Named { path, .. } = &of.kind
    {
        Some(path)
    } else {
        None
    }
}

/// The declarations of which each stands for all that have its name at one place, as a class does for
/// the namespaces beside it. One that has members of its own comes first.
fn one_of_each_name(found: Vec<Lead>) -> Vec<Lead> {
    let mut kept: Vec<Lead> = Vec::new();
    for lead in found {
        let own = &lead.row.declaration;
        let is_beside = |one: &&mut Lead| {
            let other = &one.row.declaration;
            one.row.file.id == lead.row.file.id
                && other.container == own.container
                && other.module == own.module
                && other.name == own.name
        };
        match kept.iter_mut().find(is_beside) {
            Some(one) if is_type(own.kind) && !is_type(one.row.declaration.kind) => *one = lead,
            Some(_) => {}
            None => kept.push(lead),
        }
    }
    kept
}

/// Whether an import takes in every name of a module as its own.
const fn takes_all(import: &Import) -> bool {
    import.everything && import.name.is_none()
}

/// Whether everything of a module that a file passes on has a name. What a module of JavaScript
/// gives without a name is not among it.
fn gives(passage: &Passage, name: &str) -> bool {
    name != "default" || !offers_by_code(&passage.file.language)
}

/// Whether a name is there under every condition, whichever of several it leads to.
fn is_sure(leads: &Leads) -> bool {
    !leads.leads_nowhere()
        && leads.missing.is_empty()
        && leads.found.iter().all(|lead| lead.trail.is_certain())
        && leads.modules.iter().all(|lead| lead.trail.is_certain())
}

fn deeper<T>(followed: &mut Followed, work: impl FnOnce(&mut Followed) -> T) -> Option<T> {
    if followed.depth >= MOST_PASSED_ON {
        return None;
    }
    followed.depth += 1;
    let done = work(followed);
    followed.depth -= 1;
    Some(done)
}

/// A name that is looked for in a type as one of a module is.
const fn member_of(sought: Sought<'_>, of: Side) -> Member<'_> {
    Member {
        name: sought.name,
        wanted: sought.wanted,
        of,
    }
}

fn too_far(at: &Spot, name: &str) -> Leads {
    let detail = format!("{name} is passed on by more than {MOST_PASSED_ON} modules");
    Leads::lacking(Missing::of(at.gap(GapReason::UnresolvedName, Some(detail))))
}

/// The segments of a module's path behind that of another one which holds it.
fn below<'m>(above: &ModuleRef, module: &'m ModuleRef) -> Option<(&'m String, &'m [String])> {
    let (above, path) = match (above, module) {
        (ModuleRef::Tree(above), ModuleRef::Tree(path))
        | (ModuleRef::Root(above), ModuleRef::Root(path))
        | (ModuleRef::Absolute(above), ModuleRef::Absolute(path))
        | (ModuleRef::Named(above), ModuleRef::Named(path)) => (above, path),
        (
            ModuleRef::Package {
                name: own,
                path: above,
            },
            ModuleRef::Package { name, path },
        ) if own == name => (above, path),
        (
            ModuleRef::Tree(_)
            | ModuleRef::Root(_)
            | ModuleRef::Absolute(_)
            | ModuleRef::Named(_)
            | ModuleRef::Package { .. },
            _,
        ) => return None,
    };
    path.strip_prefix(above.as_slice())?.split_first()
}
