//! What may run in place of a definition that is called.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use yw_code_model::evidence::{Evidence, StepKind};
use yw_code_model::facts::{
    Condition, DeclarationKind, NamePath, ReferenceRole, Target, Visibility,
};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::Language;
use yw_code_model::place::Site;
use yw_code_model::reader::{DeclarationRow, GraphReader, ReferenceRow, SourceFile, SymbolId};
use yw_code_model::terms::{Origin, TermKind};

use crate::engine::{Engine, Implementation};
use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::memory::Holding;
use crate::modules::{declared_here, share_names};
use crate::proof::confidence;
use crate::shadows::{Member, Side};
use crate::trail::{Lead, Leads, Trail, is_firm};
use crate::using::Using;
use crate::values::{DeclaredType, ValueKind};
use crate::wanted::{Wanted, is_contract, is_type};

/// How many of the types that choose one definition are told.
const MOST_TOLD: usize = 3;

/// How many references of one name are read at once.
const REFERENCES_AT_ONCE: usize = 1000;

/// A definition in whose place another one may be used.
pub(crate) struct Replaceable {
    /// The type itself, or the one that holds the member.
    pub holder: Arc<DeclarationRow>,
    /// The name of the member and what has it; none when the type is what is replaced.
    member: Option<(String, Side)>,
}

/// A type that stands under another one.
#[derive(Clone)]
pub(crate) struct Below {
    /// The type; none when a block gives its members to every type that fits it.
    pub row: Option<Arc<DeclarationRow>>,
    /// The block that fulfils the contract for it.
    block: Option<Arc<DeclarationRow>>,
    /// The way up to the other one, as far as it lies in the repository of the type.
    pub way: Trail,
    /// The packages by which it goes on from one repository into another, the nearest last.
    pub packages: Vec<Evidence>,
}

/// What may run in the place of one definition, by the definitions of one repository.
pub(crate) type Choices = BTreeMap<SymbolId, Choice>;

/// A definition that may run, with every type for which it does.
pub(crate) struct Choice {
    row: Arc<DeclarationRow>,
    types: BTreeSet<String>,
    /// Whether all of the types are there for tests only.
    test: bool,
    /// The surest of the ways to it.
    way: Trail,
    /// The packages by which that way leads from one repository into another.
    packages: Vec<Evidence>,
}

impl<R: GraphReader + ?Sized> Engine<'_, R> {
    pub(crate) fn replacements(
        &self,
        symbol: SymbolId,
    ) -> Result<Vec<Implementation>, EngineError> {
        let question = self.question();
        let row = question
            .lookups
            .declaration(symbol)?
            .ok_or(EngineError::NoSuchDeclaration)?;
        let Some(replaced) = question.replaceable(&row)? else {
            return Ok(Vec::new());
        };
        let own: BTreeSet<Condition> = row
            .declaration
            .conditions
            .iter()
            .chain(&row.file.conditions)
            .cloned()
            .collect();

        let mut choices = Choices::new();
        let mut seen = BTreeSet::from([replaced.holder.id()]);
        let mut waiting = VecDeque::from([Below::itself(Arc::clone(&replaced.holder))]);
        while let Some(above) = waiting.pop_front() {
            let Some(holder) = &above.row else {
                continue;
            };
            // Each type is a question of its own, so that many of them do not use up one.
            for below in self.question().directly_below(holder)? {
                let below = below.on(&above);
                self.choose(&below, replaced.sought(), Some(symbol), &mut choices)?;
                if let Some(row) = &below.row
                    && seen.insert(row.id())
                {
                    waiting.push_back(below);
                }
            }
        }
        let all = self.told_all(choices, &own, Some(&row.file))?;
        Ok(all.into_iter().map(|(one, _)| one).collect())
    }

    /// Takes in what a type puts in the place of a definition; `itself` is the one that is replaced,
    /// where it is of this repository.
    pub(crate) fn choose(
        &self,
        below: &Below,
        sought: Option<Member<'_>>,
        itself: Option<SymbolId>,
        choices: &mut Choices,
    ) -> Result<(), EngineError> {
        for lead in self.question().chosen(below, sought)? {
            if Some(lead.row.id()) == itself {
                continue;
            }
            let is_for_tests =
                lead.row.declaration.test || self.question().is_for_tests(&lead.row.file.path)?;
            let choice = Choice {
                test: is_for_tests || below.is_for_tests(),
                types: below.type_name().into_iter().collect(),
                way: below.way.clone().then(lead.trail),
                packages: below.packages.clone(),
                row: lead.row,
            };
            match choices.get_mut(&choice.row.id()) {
                None => {
                    choices.insert(choice.row.id(), choice);
                }
                Some(known) => known.join(choice, is_for_tests),
            }
        }
        Ok(())
    }

    /// The choices as an answer tells them, those for tests last, each with everything that leaves a
    /// doubt about it. `own` are the conditions under which the replaced definition stands itself,
    /// and `from` is its file, where it is of this repository.
    pub(crate) fn told_all(
        &self,
        choices: Choices,
        own: &BTreeSet<Condition>,
        from: Option<&SourceFile>,
    ) -> Result<Vec<(Implementation, Vec<Gap>)>, EngineError> {
        let mut all = Vec::new();
        for choice in choices.into_values() {
            let ends: Vec<&SourceFile> = from.into_iter().chain([&*choice.row.file]).collect();
            let stated = self.question().chain(&choice.way.steps, &ends)?;
            all.push(choice.told(own, stated));
        }
        all.sort_by(|(one, _), (other, _)| {
            let place = |one: &Implementation| one.declaration.declaration.site.span.start;
            let files = (&one.declaration.file.path, &other.declaration.file.path);
            let by_test = one.test.cmp(&other.test).then(files.0.cmp(files.1));
            by_test.then(place(one).cmp(&place(other)))
        });
        Ok(all)
    }
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// What of a definition can be replaced; none when nothing can stand in its place.
    pub fn replaceable(
        &self,
        row: &Arc<DeclarationRow>,
    ) -> Result<Option<Replaceable>, EngineError> {
        let is_replaceable = row.declaration.replaceable;
        if is_type(row.declaration.kind) {
            let holder = Arc::clone(row);
            let can_be = is_contract(row.declaration.kind) || is_replaceable;
            return Ok(can_be.then_some(Replaceable {
                holder,
                member: None,
            }));
        }
        if !is_member_to_fulfil(row) {
            return Ok(None);
        }
        let Some(container) = row.declaration.container else {
            return Ok(None);
        };
        let holder = self.lookups.declaration(SymbolId {
            file: row.file.id,
            local: container,
        })?;
        Ok(holder
            .filter(|holder| is_type(holder.declaration.kind))
            .filter(|holder| {
                is_contract(holder.declaration.kind)
                    || (is_replaceable && row.declaration.visibility != Visibility::Private)
            })
            .map(|holder| Replaceable {
                holder,
                member: Some((row.declaration.name.clone(), Side::of(&row.declaration))),
            }))
    }

    /// The types that name a type as one they stand under, or for which a block fulfils it.
    pub fn directly_below(&self, above: &DeclarationRow) -> Result<Vec<Below>, EngineError> {
        let mut all = Vec::new();
        let holding = self.what_holds(above)?;
        for name in self.names_of(above)?.union(&holding.names) {
            for row in self.lookups.subtypes(name)? {
                for supertype in &row.declaration.supertypes {
                    if !supertype.path.may_lead_to(name) {
                        continue;
                    }
                    let at = Spot {
                        file: Arc::clone(&row.file),
                        site: supertype.site,
                    };
                    let leads = self.base_named(&supertype.path, &at)?;
                    let way = match leads.way_to(above.id(), &at) {
                        Some(way) => way,
                        // Nothing says what this holds, and it is made of the type.
                        None if holding.names.contains(name)
                            && !leads.missing.is_empty()
                            && self.is_one_of(&holding, &supertype.path, &at)? =>
                        {
                            Trail {
                                gaps: leads.missing.into_iter().map(|one| one.gap).collect(),
                                ..Trail::default()
                            }
                        }
                        None => continue,
                    };
                    let mut trail = self.stands_under(&row, supertype.site, Some(above));
                    trail.by_name_of(above);
                    all.push(Below {
                        row: Some(Arc::clone(&row)),
                        block: None,
                        way: trail.then(way),
                        packages: Vec::new(),
                    });
                    break;
                }
            }
            all.extend(self.blocks_below(above, name)?);
        }
        Ok(all)
    }

    /// Whether a name leads to something that holds a type, or may do so because nobody knows where it
    /// leads, as with an attribute that is taken of an object.
    fn is_one_of(
        &self,
        holding: &Holding,
        path: &NamePath,
        at: &Spot,
    ) -> Result<bool, EngineError> {
        let leads = self.lead(path, at, Wanted::Anything)?;
        let mut missing = leads.missing.iter();
        let is_outside = missing.any(|one| one.gap.reason == GapReason::ExternalPackage);
        let mut named = leads.found.iter().map(|lead| lead.row.id());
        Ok((leads.leads_nowhere() && !is_outside) || named.any(|id| holding.holders.contains(&id)))
    }

    /// What gives a type of Python as a value. Whatever holds what one of these gives is among them,
    /// and so is that of which nobody knows what it makes of the type. Each is looked at in a question
    /// of its own, so that many of them do not use up one.
    fn what_holds(&self, of: &DeclarationRow) -> Result<Arc<Holding>, EngineError> {
        if of.file.language != Language::python() || !self.asks_for_holders {
            return Ok(Arc::default());
        }
        self.lookups.holding(of.id(), || {
            let all = self.about_holders();
            let mut holding = Holding::default();
            let mut followed = all.names_of(of)?;
            let mut waiting: Vec<String> = followed.iter().cloned().collect();
            let mut seen = BTreeSet::new();
            let is_of_python = |row: &ReferenceRow| row.file.language == Language::python();
            while let Some(name) = waiting.pop() {
                for holder in all.naming(&name, is_of_python)? {
                    if !seen.insert(holder.id()) {
                        continue;
                    }
                    let one = self.about_holders();
                    let holds_it = one.holds_the_type(&holder, of)?;
                    one.lookups.end_for(&mut holding);
                    let Some(is_known) = holds_it else {
                        continue;
                    };
                    holding.holders.insert(holder.id());
                    for other in all.names_of(&holder)? {
                        if is_known && followed.insert(other.clone()) {
                            waiting.push(other.clone());
                        }
                        holding.names.insert(other);
                    }
                }
            }
            all.lookups.end_for(&mut holding);
            Ok(holding)
        })
    }

    /// The definitions whose own text names something so, by those of its references that count.
    pub fn naming(
        &self,
        name: &str,
        counts: impl Fn(&ReferenceRow) -> bool,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let mut sources = BTreeSet::new();
        let mut after = None;
        loop {
            let page = self
                .lookups
                .references_named(name, after, REFERENCES_AT_ONCE)?;
            after = page.rows.last().map(ReferenceRow::id);
            let counting = page.rows.iter().filter(|row| counts(row));
            sources.extend(counting.filter_map(|row| {
                let source = row.reference.source?;
                Some(SymbolId {
                    file: row.file.id,
                    local: source,
                })
            }));
            if !page.more || after.is_none() {
                break;
            }
        }
        let mut naming = Vec::new();
        for source in sources {
            naming.extend(self.lookups.declaration(source)?);
        }
        Ok(naming)
    }

    /// Whether a declaration gives this type as its value; none when it surely gives something else.
    fn holds_the_type(
        &self,
        holder: &Arc<DeclarationRow>,
        of: &DeclarationRow,
    ) -> Result<Option<bool>, EngineError> {
        use DeclarationKind::{
            Alias, Constant, Enum, Field, Function, Implementation, Interface, Method, Module,
            Other, Trait, Type, Variant,
        };
        let using = match holder.declaration.kind {
            Constant | Field | Alias => Using::Reading,
            // Only one that says so gives a type. What any other one gives is no base.
            Function | Method
                if matches!(
                    holder.declaration.result.kind,
                    TermKind::Class(_) | TermKind::ValueOf(_) | TermKind::Union(_)
                ) =>
            {
                Using::Calling(None)
            }
            Function | Method | Type | Interface | Trait | Enum | Variant | Module
            | Implementation | Other => return Ok(None),
        };
        let at = Spot::of_declaration(holder);
        let values = self.used(
            declared_here(Arc::clone(holder)),
            using,
            None,
            &at,
            Origin::Declared,
        )?;
        let mut is_unknown = false;
        for value in &values {
            match &value.kind {
                ValueKind::Itself(one) if one.row.id() == of.id() => return Ok(Some(true)),
                ValueKind::Unknown(_) | ValueKind::Foreign(_) => is_unknown = true,
                ValueKind::Itself(_)
                | ValueKind::Null
                | ValueKind::Builtin(_)
                | ValueKind::Module(_)
                | ValueKind::Instance(_)
                | ValueKind::Function { .. }
                | ValueKind::All(_) => {}
            }
        }
        Ok(is_unknown.then_some(false))
    }

    fn blocks_below(&self, above: &DeclarationRow, name: &str) -> Result<Vec<Below>, EngineError> {
        let mut all = Vec::new();
        let blocks = self.lookups.implementations(name, |block| {
            block
                .contract
                .as_ref()
                .is_some_and(|contract| contract.may_lead_to(name))
        })?;
        for block in blocks {
            let at = Spot::of_declaration(&block);
            let Some(contract) = &block.declaration.contract else {
                continue;
            };
            let leads = self.lead(contract, &at, Wanted::Type)?;
            let Some(way) = leads.way_to(above.id(), &at) else {
                continue;
            };
            all.extend(self.fulfilled_by(&block, way)?);
        }
        Ok(all)
    }

    /// The first step from a type to one that it names as one it stands under.
    fn stands_under(
        &self,
        row: &DeclarationRow,
        site: Site,
        above: Option<&DeclarationRow>,
    ) -> Trail {
        let at = Spot {
            file: Arc::clone(&row.file),
            site,
        };
        let mut trail = Trail::of(self.step(&at, StepKind::Supertype, above, Origin::Declared));
        trail.through(row);
        trail
    }

    /// The types for which a block fulfils a contract, to which a way leads from the block.
    fn fulfilled_by(
        &self,
        block: &Arc<DeclarationRow>,
        to_contract: Trail,
    ) -> Result<Vec<Below>, EngineError> {
        let at = Spot::of_declaration(block);
        let step = self.step(&at, StepKind::Implementation, Some(block), Origin::Declared);
        let mut trail = Trail::of(step);
        trail.through(block);
        let way = trail.then(to_contract);
        let types = match &block.declaration.target {
            Some(target) => self.types_behind(self.lead(target, &at, Wanted::Type)?, &at)?,
            None => Leads::default(),
        };
        let mut all = Vec::new();
        for lead in &types.found {
            // Which type it is weakens the way as much as which contract.
            let mut way = way.clone();
            if let Some(to_type) = types.way_to(lead.row.id(), &at) {
                way.gaps.extend(to_type.gaps);
                way.conditions.extend(to_type.conditions);
                way.steps
                    .extend(to_type.steps.into_iter().filter(|step| !is_firm(step)));
            }
            all.push(Below {
                row: Some(Arc::clone(&lead.row)),
                block: Some(Arc::clone(block)),
                way,
                packages: Vec::new(),
            });
        }
        if types.found.is_empty() {
            all.push(Below {
                row: None,
                block: Some(Arc::clone(block)),
                way,
                packages: Vec::new(),
            });
        }
        Ok(all)
    }

    /// The types that come to stand under another one by what a declaration names in a place; none
    /// when the place does not state that. The way leads as far as this repository knows it.
    pub fn below_by(
        &self,
        row: &Arc<DeclarationRow>,
        place: &ReferenceRow,
    ) -> Result<Vec<Below>, EngineError> {
        let stated = &row.declaration;
        if stated
            .contract
            .as_ref()
            .is_some_and(|path| is_named_by(path, place))
        {
            return self.fulfilled_by(row, Trail::default());
        }
        let mut above = stated.supertypes.iter();
        let above = above.find(|above| is_named_by(&above.path, place));
        Ok(above
            .map(|above| Below {
                row: Some(Arc::clone(row)),
                block: None,
                way: self.stands_under(row, above.site, None),
                packages: Vec::new(),
            })
            .into_iter()
            .collect())
    }

    /// What a type puts in the place of a member of the type above it, or the type itself.
    fn chosen(&self, below: &Below, member: Option<Member<'_>>) -> Result<Vec<Lead>, EngineError> {
        let is_abstract = |row: &DeclarationRow| is_contract(row.declaration.kind);
        let Some(sought) = member else {
            let row = below.row.iter().filter(|row| !is_abstract(row));
            return Ok(row
                .map(|row| Lead {
                    row: Arc::clone(row),
                    trail: Trail::default(),
                })
                .collect());
        };
        let mut leads = Vec::new();
        if let Some(block) = &below.block {
            let members = self.members_named(block, sought)?;
            leads.extend(members.into_iter().map(declared_here));
        } else if let Some(row) = below.row.as_ref().filter(|row| !is_abstract(row)) {
            let at = Spot::of_declaration(row);
            let of = DeclaredType::bare(Arc::clone(row));
            // An object fulfils its contracts by what it has itself.
            let sought = if self.is_an_object(row)? {
                Member {
                    of: Side::Class,
                    ..sought
                }
            } else {
                sought
            };
            let mut held = self.held(&of, sought, &at)?.leads;
            self.beside_what_is_given(&mut held, &of, sought, &at)?;
            let doubt = held.missing.iter().map(|missing| missing.gap.clone());
            let doubt: Vec<_> = doubt
                .chain(held.choice().map(|reason| at.gap(reason, None)))
                .collect();
            leads.extend(held.found);
            for lead in &mut leads {
                lead.trail.gaps.extend(doubt.iter().cloned());
            }
        }
        for lead in &mut leads {
            let at = Spot::of_declaration(&lead.row);
            let step = self.step(&at, StepKind::Member, Some(&lead.row), Origin::Declared);
            lead.trail.steps.push(step);
            lead.trail.by_name_of(&lead.row);
        }
        Ok(leads)
    }
}

/// Whether a place inside a declaration is the one that names a type which the declaration stands
/// under by this path.
pub(crate) fn is_named_by(path: &NamePath, place: &ReferenceRow) -> bool {
    let place = &place.reference;
    let is_the_path = matches!(&place.target, Target::Path(own) if own == path);
    is_the_path || (place.role == ReferenceRole::Supertype && path.may_lead_to(&place.name))
}

/// Whether a declaration is a member that one of a type below can stand in the place of.
pub(crate) fn is_member_to_fulfil(row: &DeclarationRow) -> bool {
    match row.declaration.kind {
        DeclarationKind::Method => true,
        // A field and a method of one space fulfil each other.
        DeclarationKind::Field => share_names(&row.file.language),
        DeclarationKind::Type
        | DeclarationKind::Interface
        | DeclarationKind::Trait
        | DeclarationKind::Enum
        | DeclarationKind::Alias
        | DeclarationKind::Variant
        | DeclarationKind::Function
        | DeclarationKind::Constant
        | DeclarationKind::Module
        | DeclarationKind::Implementation
        | DeclarationKind::Other => false,
    }
}

impl Replaceable {
    /// The member that is looked for in the types below; none when the type is what is replaced.
    pub fn sought(&self) -> Option<Member<'_>> {
        self.member.as_ref().map(|(name, of)| Member {
            name,
            wanted: Wanted::CalledMember,
            of: *of,
        })
    }
}

impl Below {
    /// A type to begin with, which stands under itself without a way.
    pub fn itself(row: Arc<DeclarationRow>) -> Self {
        Self {
            row: Some(row),
            block: None,
            way: Trail::default(),
            packages: Vec::new(),
        }
    }

    /// The same as standing under everything that the type stands under which is directly above it.
    #[must_use]
    pub fn on(self, above: &Self) -> Self {
        Self {
            way: self.way.then(above.way.clone()),
            packages: above.packages.clone(),
            ..self
        }
    }

    fn type_name(&self) -> Option<String> {
        let row = self.row.as_ref().or(self.block.as_ref())?;
        Some(row.declaration.name.clone())
    }

    fn is_for_tests(&self) -> bool {
        self.row
            .iter()
            .chain(&self.block)
            .any(|row| row.declaration.test)
    }
}

impl Choice {
    /// Takes in another type for which the same definition runs.
    fn join(&mut self, other: Self, is_for_tests: bool) {
        self.types.extend(other.types);
        self.test = is_for_tests || (self.test && other.test);
        if other.way.weakness() < self.way.weakness() {
            self.way = other.way;
            self.packages = other.packages;
        }
    }

    fn told(self, own: &BTreeSet<Condition>, stated: Vec<Evidence>) -> (Implementation, Vec<Gap>) {
        let mut names: Vec<String> = self.types.iter().take(MOST_TOLD).cloned().collect();
        if self.types.len() > MOST_TOLD {
            names.push(format!("{} more", self.types.len() - MOST_TOLD));
        }
        let beyond: Vec<&str> = self
            .way
            .conditions_beyond(own)
            .into_iter()
            .map(Condition::as_str)
            .collect();
        let mut chosen_by = format!("a value of type {}", names.join(" or "));
        if !beyond.is_empty() {
            chosen_by = format!("{chosen_by}, compiled under {}", beyond.join(", "));
        }
        let mut evidence = self.packages;
        evidence.extend(stated);
        let one = Implementation {
            declaration: DeclarationRow::clone(&self.row),
            test: self.test,
            chosen_by,
            confidence: confidence(self.way.is_firm() && beyond.is_empty()),
            evidence,
        };
        (one, self.way.doubts().collect())
    }
}
