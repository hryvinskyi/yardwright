//! Which declaration the member of a type is.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::{Declaration, SupertypeRole};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};
use yw_code_model::terms::{Origin, TermKind};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::linear::Order;
use crate::modules::{Followed, Sees, Sought, declared_here};
use crate::trail::{Lead, Leads, Missing, Trail};
use crate::types::{Taken, arguments_of_block};
use crate::values::{DeclaredType, Foreign, Given, Setting, Value, ValueKind};
use crate::wanted::Wanted;

/// What a type holds of a name by itself and by what it extends, without what it only promises.
pub(crate) struct Held {
    pub leads: Leads,
    /// The types that were looked at and do not surely have it, each with the way to it.
    passed: Vec<Lead>,
    /// Whether a type has some of the finds only for arguments that may be others than its own, so
    /// that what comes later may be meant.
    is_open: bool,
}

/// What a type has of a name by itself.
struct Own {
    leads: Leads,
    /// Whether it has them only for arguments that may be others than its own.
    is_open: bool,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// Where a member leads that is taken of one type of a value.
    pub fn member(&self, value: &Value, taken: Taken<'_>, at: &Spot) -> Result<Leads, EngineError> {
        let nothing = || {
            let detail = format!("{}::{}", value.kind.name(), taken.name);
            Leads::lacking(Missing::of(at.gap(GapReason::UnresolvedName, Some(detail))))
        };
        let Taken { name, wanted, .. } = taken;
        let is_certain = value.trail.is_certain();
        let mut leads = match &value.kind {
            ValueKind::Instance(of) | ValueKind::Itself(of) => {
                self.nearest(of, name, wanted, at)?
            }
            ValueKind::Module(module) => {
                let sought = Sought {
                    name,
                    wanted: wanted.in_module(),
                    across_languages: true,
                    sees: Sees::OfferedFirst,
                };
                let room = self.look_in(module, at, sought, &mut Followed::default())?;
                if room.leads.is_silent() {
                    Leads::lacking(room.lacking(at, name))
                } else {
                    room.leads
                }
            }
            // The type that has the member is the one that is meant, whatever is not known of the
            // others.
            ValueKind::All(parts) => {
                let mut having = Leads::default();
                let mut lacking = Leads::default();
                for part in parts {
                    let leads = self.member(part, taken, at)?;
                    if leads.leads_nowhere() {
                        lacking.join(leads);
                    } else {
                        having.join(leads);
                    }
                }
                having = if having.leads_nowhere() {
                    lacking
                } else {
                    having
                };
                having.merge();
                return Ok(having.behind(&value.trail));
            }
            ValueKind::Builtin(written) => {
                let of = Foreign {
                    written: written.clone(),
                    missing: None,
                    given: None,
                };
                self.member_of_foreign(&of, taken, is_certain, at)?
            }
            ValueKind::Foreign(of) => self.member_of_foreign(of, taken, is_certain, at)?,
            ValueKind::Unknown(gap) => Leads::lacking(Missing::of(gap.clone())),
            ValueKind::Null | ValueKind::Function { .. } => nothing(),
        };
        let step = |to: Option<&DeclarationRow>| self.step(at, StepKind::Member, to, taken.origin);
        for lead in &mut leads.found {
            let step = step(Some(&lead.row));
            lead.trail.steps.push(step);
        }
        for lead in &mut leads.modules {
            lead.trail.steps.push(step(None));
        }
        // What is not here is known only of a type that the value surely has.
        if !is_certain {
            for missing in &mut leads.missing {
                if missing.gap.reason == GapReason::MemberNotHere {
                    missing.gap.reason = GapReason::UnresolvedName;
                }
            }
        }
        leads.merge();
        Ok(leads.behind(&value.trail))
    }

    /// The nearest declaration of a member: what the type holds, or else what a contract of it
    /// promises, or else what a block gives to every type.
    pub fn nearest(
        &self,
        of: &DeclaredType,
        name: &str,
        wanted: Wanted,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        if let Some(variant) = &of.variant {
            let own = self.members_named(variant, name, wanted)?;
            if !own.is_empty() {
                return Ok(Leads {
                    found: own.into_iter().map(declared_here).collect(),
                    ..Leads::default()
                });
            }
        }
        let held = self.held(of, name, wanted, at)?;
        let mut leads = held.leads;
        if !leads.found.is_empty() && !held.is_open {
            return Ok(leads);
        }
        // A base that is not known could have it, and would come before every contract.
        let mut promised = self.promised(&held.passed, name, wanted, at)?;
        if held.is_open {
            leads.join(promised);
            return Ok(leads);
        }
        if promised.found.is_empty() {
            leads.missing.append(&mut promised.missing);
        } else {
            leads.found = promised.found;
            return Ok(leads);
        }
        for lead in &held.passed {
            if self.lookups.registers_members(&lead.row)? {
                let detail = Some(format!("{}::{name}", of.row.qualified));
                let gap = at.gap(GapReason::DynamicRegistration, detail);
                return Ok(Leads::lacking(Missing::of(gap)));
            }
        }
        leads.found = self.given_to_every(name, wanted, at)?.found;
        if leads.is_silent() {
            let missing = self.why_it_lacks(&of.row, &held.passed, name, wanted, at)?;
            leads.missing.push(missing);
        }
        Ok(leads)
    }

    /// Looks through a type and everything it extends. Where the language fixes the order of all
    /// these types, the first one that has the name is meant. Elsewhere each type it extends is gone
    /// through by itself: which of two comes first differs from language to language, so both are
    /// told.
    pub fn held(
        &self,
        of: &DeclaredType,
        name: &str,
        wanted: Wanted,
        at: &Spot,
    ) -> Result<Held, EngineError> {
        let mut held = Held {
            leads: Leads::default(),
            passed: Vec::new(),
            is_open: false,
        };
        let mut seen = BTreeSet::new();
        let order = self.order_of(&of.row)?;
        let is_ordered = matches!(order, Order::Known(_));
        let mut branches = match order {
            Order::Known(order) => VecDeque::from(order),
            Order::Contradicted => {
                let detail = format!("the bases of {} have no order", of.row.qualified);
                let gap = at.gap(GapReason::SeveralTargets, Some(detail));
                held.leads.missing.push(Missing::of(gap));
                VecDeque::from([start(&of.row)])
            }
            Order::Open => VecDeque::from([start(&of.row)]),
        };
        while let Some(branch) = branches.pop_front() {
            if !seen.insert(branch.row.id()) {
                continue;
            }
            if !self.takes_a_step() {
                held.leads.missing.push(too_large(at));
                break;
            }
            // What a type below gives to one that it extends is not known.
            let given = of.given.as_ref().filter(|_| branch.row.id() == of.row.id());
            let own = self.own_member(&branch.row, given, name, wanted)?;
            let is_settled = !own.leads.found.is_empty() && !own.is_open;
            held.is_open |= own.is_open;
            held.leads.join(own.leads.behind(&branch.trail));
            if is_settled && is_ordered {
                break;
            }
            if is_settled {
                continue;
            }
            if is_ordered {
                held.passed.push(branch);
                continue;
            }
            let mixed = self.mixed_in(&branch, name, wanted, &mut seen, &mut held, at)?;
            let is_mixed_in = !mixed.found.is_empty();
            held.leads.join(mixed);
            if is_mixed_in {
                continue;
            }
            let above = self
                .above(&branch.row, &[SupertypeRole::Extends])?
                .behind(&branch.trail);
            held.leads.missing.extend(above.missing);
            branches.extend(above.found);
            held.passed.push(branch);
        }
        Ok(held)
    }

    /// What a type takes in as its own, before anything that it extends.
    fn mixed_in(
        &self,
        into: &Lead,
        name: &str,
        wanted: Wanted,
        seen: &mut BTreeSet<SymbolId>,
        held: &mut Held,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        const ROLES: [SupertypeRole; 2] = [SupertypeRole::Mixes, SupertypeRole::Extends];
        let first = self
            .above(&into.row, &[SupertypeRole::Mixes])?
            .behind(&into.trail);
        let mut leads = Leads {
            missing: first.missing,
            ..Leads::default()
        };
        let mut waiting = VecDeque::from(first.found);
        while let Some(mixin) = waiting.pop_front() {
            if !seen.insert(mixin.row.id()) {
                continue;
            }
            if !self.takes_a_step() {
                leads.missing.push(too_large(at));
                break;
            }
            let own = self.own_member(&mixin.row, None, name, wanted)?;
            let is_settled = !own.leads.found.is_empty() && !own.is_open;
            held.is_open |= own.is_open;
            leads.join(own.leads.behind(&mixin.trail));
            if is_settled {
                continue;
            }
            let above = self.above(&mixin.row, &ROLES)?.behind(&mixin.trail);
            leads.missing.extend(above.missing);
            waiting.extend(above.found);
            held.passed.push(mixin);
        }
        Ok(leads)
    }

    /// What the contracts of some types promise under a name.
    fn promised(
        &self,
        types: &[Lead],
        name: &str,
        wanted: Wanted,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        let mut all = Leads::default();
        for lead in types {
            let mut contracts = self.above(&lead.row, &[SupertypeRole::Implements])?;
            contracts.join(self.contracts_given(&lead.row)?);
            all.join(contracts.behind(&lead.trail));
        }
        self.promised_by(all, name, wanted, at)
    }

    /// What some contracts, and those above them, promise under a name.
    pub fn promised_by(
        &self,
        contracts: Leads,
        name: &str,
        wanted: Wanted,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        let mut leads = Leads {
            missing: contracts.missing,
            ..Leads::default()
        };
        let mut seen = BTreeSet::new();
        let mut waiting = VecDeque::from(contracts.found);
        while let Some(contract) = waiting.pop_front() {
            if !seen.insert(contract.row.id()) {
                continue;
            }
            if !self.takes_a_step() {
                leads.missing.push(too_large(at));
                break;
            }
            let own = self.members_named(&contract.row, name, wanted)?;
            if !own.is_empty() {
                leads.found.extend(own.into_iter().map(|row| {
                    let lead = declared_here(row);
                    Lead {
                        trail: contract.trail.clone().then(lead.trail),
                        row: lead.row,
                    }
                }));
                continue;
            }
            let above = self
                .above(
                    &contract.row,
                    &[SupertypeRole::Extends, SupertypeRole::Implements],
                )?
                .behind(&contract.trail);
            leads.missing.extend(above.missing);
            waiting.extend(above.found);
        }
        Ok(leads)
    }

    /// What a type has under a name in its own text, in the blocks that give it members, and in
    /// those by which it fulfils a contract, the first of these that surely has any. A block that has
    /// the name and of which it is not known whose it is may be a nearer one than what is found
    /// later, and so may be what a macro declares in one of these places.
    fn own_member(
        &self,
        row: &Arc<DeclarationRow>,
        given: Option<&Arc<Given>>,
        name: &str,
        wanted: Wanted,
    ) -> Result<Own, EngineError> {
        let mut leads = Leads {
            found: self
                .members_named(row, name, wanted)?
                .into_iter()
                .map(declared_here)
                .collect(),
            ..Leads::default()
        };
        let mut is_settled = !leads.found.is_empty();
        let unseen = |holder: &DeclarationRow| -> Result<Option<Missing>, EngineError> {
            let expanded = self.lookups.macro_in(holder)?;
            Ok(expanded.map(|gap| {
                Missing::of(Gap {
                    detail: Some(name.to_owned()),
                    ..gap
                })
            }))
        };
        if !is_settled {
            leads.missing.extend(unseen(row)?);
        }
        for (fulfils, by_alias) in [(false, false), (false, true), (true, false), (true, true)] {
            if is_settled && !(fulfils && by_alias) {
                break;
            }
            let blocks = if by_alias {
                self.blocks_by_alias(row, name, wanted, fulfils)?
            } else {
                self.blocks_of(row, fulfils)?
            };
            let mut hidden = Vec::new();
            for block in blocks {
                let members = self.members_named(&block, name, wanted)?;
                if members.is_empty() {
                    if let Some(missing) = unseen(&block)?
                        && self.way_from_block(row, &block)?.is_some()
                    {
                        hidden.push(missing);
                    }
                    continue;
                }
                let Some(way) = self.way_from_block(row, &block)? else {
                    leads.missing.extend(self.whose(&block)?);
                    continue;
                };
                is_settled |= self.is_for(&block, row, given)?;
                leads.found.extend(members.into_iter().map(|member| {
                    let lead = declared_here(member);
                    Lead {
                        trail: way.clone().then(lead.trail),
                        row: lead.row,
                    }
                }));
            }
            if !is_settled {
                leads.missing.append(&mut hidden);
            }
        }
        Ok(Own {
            is_open: !leads.found.is_empty() && !is_settled,
            leads,
        })
    }

    /// Whether a block of a type is surely one for the arguments that the type was given.
    fn is_for(
        &self,
        block: &DeclarationRow,
        row: &DeclarationRow,
        given: Option<&Arc<Given>>,
    ) -> Result<bool, EngineError> {
        let arguments = arguments_of_block(block);
        let parameters = &row.declaration.generics;
        // Without names it is not known how many there are.
        if parameters.is_empty() {
            return Ok(true);
        }
        if arguments.len() != parameters.len() {
            let says_nothing = matches!(block.declaration.result.kind, TermKind::Unknown(_));
            return Ok(says_nothing);
        }
        let setting = Setting {
            at: Spot::of_declaration(block),
            inside: Some(block.id()),
            this: None,
            given: None,
            own: true,
        };
        let mut names = BTreeSet::new();
        for (position, argument) in arguments.iter().enumerate() {
            if let TermKind::Parameter { name, .. } = &argument.kind {
                if names.insert(name) {
                    continue;
                }
                return Ok(false);
            }
            let Some(given) = given else {
                return Ok(false);
            };
            let Some(own) = given.arguments.get(position) else {
                return Ok(false);
            };
            let own = self.evaluate(own, &given.setting)?;
            let wanted = self.evaluate(argument, &setting)?;
            if !self.are_the_same(&own, &wanted)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The members of this name that a declaration holds directly. A name that is read and not
    /// called is that of a field when there is one.
    pub fn members_named(
        &self,
        holder: &DeclarationRow,
        name: &str,
        wanted: Wanted,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let fits = |wanted: Wanted| {
            move |member: &Declaration| member.name == name && wanted.admits(member.kind)
        };
        if wanted == Wanted::Value {
            let fields = self.lookups.members(holder, fits(Wanted::Field))?;
            if !fields.is_empty() {
                return Ok(fields);
            }
        }
        self.lookups.members(holder, fits(wanted))
    }

    /// The blocks that may give a type its members, with a contract that they fulfil or without.
    pub fn blocks_of(
        &self,
        row: &DeclarationRow,
        fulfils: bool,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let mut blocks: Vec<Arc<DeclarationRow>> = Vec::new();
        for name in self.names_of(row)? {
            let found = self.lookups.implementations(&name, |block| {
                block.contract.is_some() == fulfils
                    && block
                        .target
                        .as_ref()
                        .is_some_and(|target| target.may_lead_to(&name))
            })?;
            for block in found {
                if blocks.iter().all(|known| known.id() != block.id()) {
                    blocks.push(block);
                }
            }
        }
        Ok(blocks)
    }

    /// Everything that a type holds, that of its blocks too, in no order.
    pub fn members_of_type(
        &self,
        row: &DeclarationRow,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let mut members = self.lookups.members(row, |_| true)?;
        for fulfils in [false, true] {
            for block in self.blocks_of(row, fulfils)? {
                if self.way_from_block(row, &block)?.is_some() {
                    members.extend(self.lookups.members(&block, |_| true)?);
                }
            }
        }
        Ok(members)
    }

    /// Whether a type has a member of this name by itself, or may have one.
    pub fn may_have_itself(
        &self,
        row: &Arc<DeclarationRow>,
        name: &str,
        wanted: Wanted,
    ) -> Result<bool, EngineError> {
        Ok(!self.own_member(row, None, name, wanted)?.leads.is_silent())
    }

    /// The name of a declaration, and those under which modules may pass it on, each of the names
    /// that one gave before.
    pub fn names_of(&self, row: &DeclarationRow) -> Result<BTreeSet<String>, EngineError> {
        let own = row.declaration.name.clone();
        let mut names = BTreeSet::from([own.clone()]);
        let mut waiting = vec![own];
        while let Some(name) = waiting.pop() {
            for alias in self.lookups.aliases(&name)?.iter() {
                let import = &alias.import;
                let other = import.name.as_ref();
                if let Some(other) = other.filter(|_| import.exported && !import.everything)
                    && names.insert(other.clone())
                {
                    waiting.push(other.clone());
                }
            }
        }
        Ok(names)
    }

    /// The way from a block to the type it gives members to; none when it is a block of another
    /// type.
    pub fn way_from_block(
        &self,
        row: &DeclarationRow,
        block: &DeclarationRow,
    ) -> Result<Option<Trail>, EngineError> {
        let Some(target) = &block.declaration.target else {
            return Ok(None);
        };
        let at = Spot::of_declaration(block);
        let leads = self.types_behind(self.lead(target, &at, Wanted::Type)?, &at)?;
        let Some(way) = leads.way_to(row.id(), &at) else {
            return Ok(None);
        };
        let step = self.step(&at, StepKind::Implementation, Some(block), Origin::Declared);
        let mut trail = Trail::of(step);
        trail.through(block);
        Ok(Some(trail.then(way)))
    }

    /// Why it is not known to which type a block gives its members; nothing when it is known.
    fn whose(&self, block: &DeclarationRow) -> Result<Vec<Missing>, EngineError> {
        let Some(target) = &block.declaration.target else {
            return Ok(Vec::new());
        };
        let leads = self.lead(target, &Spot::of_declaration(block), Wanted::Type)?;
        if !leads.found.is_empty() {
            return Ok(Vec::new());
        }
        let is_unknown = |one: &Missing| one.gap.reason != GapReason::ExternalPackage;
        Ok(leads.missing.into_iter().filter(is_unknown).collect())
    }

    /// The types that a declaration names as those it stands under in one of these roles.
    pub fn above(
        &self,
        row: &DeclarationRow,
        roles: &[SupertypeRole],
    ) -> Result<Leads, EngineError> {
        let mut all = Leads::default();
        for supertype in &row.declaration.supertypes {
            if !roles.contains(&supertype.role) {
                continue;
            }
            let at = Spot {
                file: Arc::clone(&row.file),
                site: supertype.site,
            };
            let leads = self.lead(&supertype.path, &at, Wanted::Type)?;
            all.join(self.by_step(leads, StepKind::Supertype, &at));
        }
        Ok(all)
    }

    /// The contracts that blocks fulfil for a type.
    pub fn contracts_given(&self, row: &DeclarationRow) -> Result<Leads, EngineError> {
        let mut all = Leads::default();
        for block in self.blocks_of(row, true)? {
            let (Some(contract), Some(way)) = (
                &block.declaration.contract,
                self.way_from_block(row, &block)?,
            ) else {
                continue;
            };
            let at = Spot::of_declaration(&block);
            let leads = self.lead(contract, &at, Wanted::Type)?;
            let leads = leads.in_doubt(&at).behind(&way);
            all.found.extend(leads.found);
            all.missing.extend(leads.missing);
        }
        Ok(all)
    }

    /// Puts a step before each way. Where several things fit, none of the ways is certain.
    fn by_step(&self, mut leads: Leads, what: StepKind, at: &Spot) -> Leads {
        leads = leads.in_doubt(at);
        for lead in &mut leads.found {
            let step = self.step(at, what, Some(&lead.row), Origin::Declared);
            lead.trail = Trail::of(step).then(std::mem::take(&mut lead.trail));
        }
        leads
    }
}

fn start(row: &Arc<DeclarationRow>) -> Lead {
    Lead {
        row: Arc::clone(row),
        trail: Trail::default(),
    }
}

fn too_large(at: &Spot) -> Missing {
    Missing::of(at.gap(GapReason::TermTooLarge, None))
}
