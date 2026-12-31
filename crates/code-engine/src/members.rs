//! Which declaration the member of a type is.

mod by_contract;
mod reach;

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::{Declaration, DeclarationKind, FileModule, SupertypeRole};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::Language;
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};
use yw_code_model::terms::{Origin, Term, TermKind};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::linear::Order;
use crate::modules::{Followed, Room, Sees, Sought, declared_here, share_names};
use crate::shadows::{Member, Side};
use crate::trail::{Lead, Leads, Missing, ModuleLead, Trail};
use crate::using::Taken;
use crate::values::{DeclaredType, Foreign, Given, Setting, Value, ValueKind};
use crate::wanted::{Wanted, holds_a_value, is_contract};

/// What a type holds of a name by itself and by what it extends, without what it only promises.
pub(crate) struct Held {
    pub leads: Leads,
    /// The members of the name that the place may not name.
    kept: Vec<Lead>,
    /// The types that were looked at and do not surely have it, each with the way to it.
    passed: Vec<Lead>,
    /// Whether a type has some of the finds only for arguments that may be others than its own, or
    /// only when its code gave them, so that what comes later may be meant.
    is_open: bool,
    /// Whether the nearest type that has the name keeps it from the place, in a language where the
    /// program then ends and never takes what a type further up has.
    is_refused: bool,
}

/// What a type has of a name by itself.
struct Own {
    leads: Leads,
    /// What it has as well, and the place may not name.
    kept: Vec<Lead>,
    /// Whether it has them only for arguments that may be others than its own, or when its code
    /// gave them.
    is_open: bool,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// Where a member leads that is taken of one type of a value.
    pub fn member(&self, value: &Value, taken: Taken<'_>, at: &Spot) -> Result<Leads, EngineError> {
        if let ValueKind::All(parts) = &value.kind {
            let leads = self.member_of_one(parts, taken, at)?;
            return Ok(leads.behind(&value.trail));
        }
        let is_certain = value.trail.is_certain();
        let mut leads = match value.kind.contract() {
            Some(contract) => self.member_by_contract(&value.kind, contract, taken, at)?,
            None => self.member_by_type(&value.kind, taken, is_certain, at)?,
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

    /// Where a member leads of something that is of all these types at once. The type that has the
    /// member is the one that is meant, whatever is not known of the others.
    fn member_of_one(
        &self,
        types: &[Value],
        taken: Taken<'_>,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        let mut having = Leads::default();
        let mut lacking = Leads::default();
        for one in types {
            let leads = self.member(one, taken, at)?;
            if leads.leads_nowhere() {
                lacking.join(leads);
            } else {
                having.join(leads);
            }
        }
        let mut leads = if having.leads_nowhere() {
            lacking
        } else {
            having
        };
        leads.merge();
        Ok(leads)
    }

    fn member_by_type(
        &self,
        kind: &ValueKind,
        taken: Taken<'_>,
        is_certain: bool,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        let nothing = || {
            let detail = format!("{}::{}", kind.name(), taken.name);
            Leads::lacking(Missing::of(at.gap(GapReason::UnresolvedName, Some(detail))))
        };
        let Taken { name, wanted, .. } = taken;
        let of_side = |of: Side| Member { name, wanted, of };
        match kind {
            ValueKind::Instance(of) => self.nearest_of(of, of_side(Side::Object), at),
            // Who calls a class makes an object of it. What the class says of calling holds for its
            // objects.
            ValueKind::Itself(of) if calls_the_value(name, at) => Ok(Leads {
                found: vec![declared_here(Arc::clone(&of.row))],
                ..Leads::default()
            }),
            ValueKind::Itself(of) => {
                let sought = of_side(Side::Class);
                let mut leads = self.nearest_of(of, sought, at)?;
                if is_the_called_class(taken.receiver) {
                    self.beside_a_private_one(&mut leads, &of.row, sought, at)?;
                }
                Ok(leads)
            }
            ValueKind::Module(module) => {
                let room = self.offered(module, name, wanted, at)?;
                Ok(if room.leads.is_silent() {
                    Leads::lacking(room.lacking(at, name))
                } else {
                    room.leads
                })
            }
            ValueKind::Builtin(written) => {
                let of = Foreign {
                    written: written.clone(),
                    missing: None,
                    given: None,
                    contract: None,
                };
                self.member_of_foreign(&of, taken, is_certain, at)
            }
            ValueKind::Foreign(of) => self.member_of_foreign(of, taken, is_certain, at),
            ValueKind::Unknown(gap) => Ok(Leads::lacking(Missing::of(gap.clone()))),
            ValueKind::Function { result, setting } => {
                if !is_the_call(name, at) {
                    return Ok(nothing());
                }
                // One that only a type states answers the call itself, and has no code to lead to.
                let function = self.declared_function(result, setting)?;
                Ok(Leads {
                    found: function.into_iter().map(declared_here).collect(),
                    ..Leads::default()
                })
            }
            ValueKind::Null | ValueKind::All(_) => Ok(nothing()),
        }
    }

    /// The declaration that a function as a value is; none for one that only a type or an expression
    /// states.
    fn declared_function(
        &self,
        result: &Term,
        setting: &Setting,
    ) -> Result<Option<Arc<DeclarationRow>>, EngineError> {
        let Some(inside) = setting.inside else {
            return Ok(None);
        };
        let row = self.lookups.declaration(inside)?;
        // The setting of any other function is that of the declaration whose text states it.
        Ok(row.filter(|row| {
            !holds_a_value(row.declaration.kind)
                && !setting.own
                && row.declaration.site == setting.at.site
                && row.declaration.result == *result
        }))
    }

    /// The nearest declaration of a member, and beside it what a block gives to every type where
    /// that may be meant as well.
    pub fn nearest(
        &self,
        of: &DeclaredType,
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        if sought.of == Side::Object
            && let Some(own) = self.private_of_the_place(&of.row, sought, at)?
        {
            return Ok(Leads {
                found: own,
                ..Leads::default()
            });
        }
        let mut leads = self.nearest_by_type(of, sought, at)?;
        if self.may_be_given_to_every(&of.row, &leads.found, sought)? {
            leads.found.extend(self.given_beside(of, sought, at)?);
            leads.merge();
        }
        Ok(leads)
    }

    /// The nearest declaration of a member: what the type holds, or else what a contract of it
    /// promises, or else what a block gives to every type. A member that the place may not name is told
    /// only where nothing else could be meant, and as a doubtful one.
    fn nearest_by_type(
        &self,
        of: &DeclaredType,
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        if let Some(variant) = &of.variant {
            let own = self.members_named(variant, sought)?;
            if !own.is_empty() {
                return Ok(Leads {
                    found: own.into_iter().map(declared_here).collect(),
                    ..Leads::default()
                });
            }
        }
        let held = self.held(of, sought, at)?;
        let mut leads = held.leads;
        if !leads.leads_nowhere() && !held.is_open {
            return Ok(leads);
        }
        if held.is_refused {
            let answers = self.answers_for_any(&of.row, &held.passed, sought, at)?;
            match answers {
                Some(answers) => leads.missing.push(answers),
                None => leads.found = held.kept,
            }
            return Ok(leads);
        }
        // A base that is not known could have it, and would come before every contract.
        let mut promised = self.promised(&held.passed, sought, at)?;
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
        if let Some(answers) = self.answers_for_any(&of.row, &held.passed, sought, at)? {
            return Ok(Leads::lacking(answers));
        }
        leads.found = self.given_to_every(sought, at)?.found;
        if leads.found.is_empty() {
            leads.found = held.kept;
        }
        // What a package gives the type says nothing of what code here may give it.
        let is_elsewhere = |one: &Missing| one.gap.reason == GapReason::ExternalPackage;
        if leads.found.is_empty() && leads.missing.iter().all(is_elsewhere) {
            let missing = self.why_it_lacks(&of.row, &held.passed, sought, at)?;
            if leads.missing.is_empty() || missing.gap.reason != GapReason::MemberNotHere {
                leads.missing.push(missing);
            }
        }
        Ok(leads)
    }

    /// The gap that some types leave when one of them gets members while the program runs, and so may
    /// answer for any name.
    fn answers_for_any(
        &self,
        row: &DeclarationRow,
        types: &[Lead],
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<Option<Missing>, EngineError> {
        for lead in types {
            if self.lookups.registers_members(&lead.row)? {
                let detail = Some(format!("{}::{}", row.qualified, sought.name));
                let gap = at.gap(GapReason::DynamicRegistration, detail);
                return Ok(Some(Missing::of(gap)));
            }
        }
        Ok(None)
    }

    /// Looks through a type and everything it extends. Where the language fixes the order of all
    /// these types, the first one that has the name is meant. Elsewhere each type it extends is gone
    /// through by itself: which of two comes first differs from language to language, so both are
    /// told.
    pub fn held(
        &self,
        of: &DeclaredType,
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<Held, EngineError> {
        let mut held = Held {
            leads: Leads::default(),
            kept: Vec::new(),
            passed: Vec::new(),
            is_open: false,
            is_refused: false,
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
            let own = self.own_member(&branch.row, given, &branch.row, sought, at)?;
            let is_settled = !own.leads.found.is_empty() && !own.is_open;
            held.is_refused |= is_refused(&branch.row, &own);
            let may_be_another = self.may_be_spread_over(&branch.row, &own.leads.found)?;
            held.is_open |= own.is_open;
            held.kept.extend(behind(own.kept, &branch.trail));
            held.leads.join(own.leads.behind(&branch.trail));
            if is_settled && is_ordered {
                break;
            }
            if is_settled && !may_be_another {
                continue;
            }
            if is_ordered {
                held.passed.push(branch);
                continue;
            }
            if !held.is_refused {
                let mixed = self.mixed_in(&branch, sought, &mut seen, &mut held, at)?;
                let is_mixed_in = !mixed.leads_nowhere();
                held.leads.join(mixed);
                if is_mixed_in || is_settled {
                    continue;
                }
            }
            if held.is_refused {
                held.passed.extend(self.with_all_above(branch)?);
                continue;
            }
            let above = self
                .above(&branch.row, &[SupertypeRole::Extends])?
                .behind(&branch.trail);
            held.leads.missing.extend(elsewhere(above.missing, sought));
            branches.extend(above.found);
            held.passed.push(branch);
        }
        held.doubt_what_was_passed();
        Ok(held)
    }

    /// A type and all that it surely extends or takes in.
    fn with_all_above(&self, lead: Lead) -> Result<Vec<Lead>, EngineError> {
        const ROLES: [SupertypeRole; 2] = [SupertypeRole::Mixes, SupertypeRole::Extends];
        let mut seen = BTreeSet::new();
        let mut all = Vec::new();
        let mut waiting = VecDeque::from([lead]);
        while let Some(lead) = waiting.pop_front() {
            if !seen.insert(lead.row.id()) || !self.takes_a_step() {
                continue;
            }
            waiting.extend(self.above(&lead.row, &ROLES)?.behind(&lead.trail).found);
            all.push(lead);
        }
        Ok(all)
    }

    /// What a type takes in as its own, before anything that it extends.
    fn mixed_in(
        &self,
        into: &Lead,
        sought: Member<'_>,
        seen: &mut BTreeSet<SymbolId>,
        held: &mut Held,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        const ROLES: [SupertypeRole; 2] = [SupertypeRole::Mixes, SupertypeRole::Extends];
        let first = self
            .above(&into.row, &[SupertypeRole::Mixes])?
            .behind(&into.trail);
        let mut leads = Leads {
            missing: elsewhere(first.missing, sought).collect(),
            ..Leads::default()
        };
        let mut modules = first.modules;
        let mut waiting = VecDeque::from(first.found);
        while let Some(mixin) = waiting.pop_front() {
            if !seen.insert(mixin.row.id()) {
                continue;
            }
            if !self.takes_a_step() {
                leads.missing.push(too_large(at));
                break;
            }
            let own = self.own_member(&mixin.row, None, &into.row, sought, at)?;
            let is_settled = !own.leads.found.is_empty() && !own.is_open;
            held.is_refused |= is_refused(&mixin.row, &own);
            let may_be_another = self.may_be_spread_over(&mixin.row, &own.leads.found)?;
            held.is_open |= own.is_open;
            held.kept.extend(behind(own.kept, &mixin.trail));
            leads.join(own.leads.behind(&mixin.trail));
            if is_settled && !may_be_another {
                continue;
            }
            let above = self.above(&mixin.row, &ROLES)?.behind(&mixin.trail);
            leads.missing.extend(elsewhere(above.missing, sought));
            modules.extend(above.modules);
            waiting.extend(above.found);
            if !is_settled {
                held.passed.push(mixin);
            }
        }
        let mut lacking = Vec::new();
        for ModuleLead { module, trail } in modules {
            if !self.takes_a_step() {
                leads.missing.push(too_large(at));
                break;
            }
            let room = self.offered(&module, sought.name, sought.wanted, at)?;
            // What a module may have unseen could be meant whatever else is found. That it has no
            // such name says something only where nothing has it.
            if room.leads.is_silent() {
                let missing = room.lacking(at, sought.name);
                if room.hides.is_some() {
                    leads.missing.push(missing);
                } else {
                    lacking.push(missing);
                }
            } else {
                leads.join(room.leads.behind(&trail));
            }
        }
        if leads.leads_nowhere() && held.leads.leads_nowhere() {
            leads.missing.append(&mut lacking);
        }
        Ok(leads)
    }

    /// What a module offers under a name to a place that takes a member of it.
    fn offered(
        &self,
        module: &FileModule,
        name: &str,
        wanted: Wanted,
        at: &Spot,
    ) -> Result<Room, EngineError> {
        let sought = Sought {
            name,
            wanted: wanted.in_module(),
            across_languages: true,
            sees: Sees::OfferedFirst,
        };
        self.look_in(module, at, sought, &mut Followed::default())
    }

    /// Whether what is spread in an object may have taken the place of the members that the object
    /// writes out itself.
    fn may_be_spread_over(&self, row: &DeclarationRow, own: &[Lead]) -> Result<bool, EngineError> {
        let mut above = row.declaration.supertypes.iter();
        Ok(above.any(|above| above.role == SupertypeRole::Mixes)
            && own.iter().any(|lead| lead.row.declaration.rebound)
            && self.is_an_object(row)?)
    }

    /// What the contracts of some types promise under a name.
    fn promised(
        &self,
        types: &[Lead],
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        let mut all = Leads::default();
        for lead in types {
            let mut contracts = self.above(&lead.row, &[SupertypeRole::Implements])?;
            contracts.join(self.contracts_given(&lead.row)?);
            all.join(contracts.behind(&lead.trail));
        }
        let mut sought = sought;
        if let [only] = types
            && self.is_an_object(&only.row)?
        {
            // What a contract says of its values, an object that fulfils it says of itself.
            sought.of = Side::Object;
        }
        self.promised_by(all, sought, at)
    }

    /// What some contracts, and those above them, promise under a name.
    pub fn promised_by(
        &self,
        contracts: Leads,
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        let mut leads = Leads {
            missing: elsewhere(contracts.missing, sought).collect(),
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
            let own = self.members_named(&contract.row, sought)?;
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
            leads.missing.extend(elsewhere(above.missing, sought));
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
        owner: &Arc<DeclarationRow>,
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<Own, EngineError> {
        let own = self.members_named(row, sought)?.into_iter();
        let (found, mut kept) = self.by_reach(own.map(declared_here).collect(), owner, at)?;
        let mut leads = Leads {
            found,
            ..Leads::default()
        };
        let mut is_settled =
            !leads.found.is_empty() && !self.may_not_be_there(&leads.found, sought.wanted)?;
        let unseen = |holder: &DeclarationRow| -> Result<Option<Missing>, EngineError> {
            let expanded = self.lookups.macro_in(holder)?;
            Ok(expanded.map(|gap| {
                Missing::of(Gap {
                    detail: Some(sought.name.to_owned()),
                    ..gap
                })
            }))
        };
        if !is_settled {
            leads.missing.extend(unseen(row)?);
        }
        let mut is_of_the_type = is_settled;
        for (fulfils, by_alias) in [(false, false), (false, true), (true, false), (true, true)] {
            if is_settled && !(fulfils && by_alias) {
                break;
            }
            let blocks = if by_alias {
                self.blocks_by_alias(row, sought, fulfils)?
            } else {
                self.blocks_of(row, fulfils)?
            };
            let mut hidden = Vec::new();
            for block in blocks {
                let members = self.members_named(&block, sought)?;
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
                let members = behind(members.into_iter().map(declared_here).collect(), &way);
                let found = if fulfils {
                    members.collect()
                } else {
                    let (found, not_to_name) = self.by_reach(members.collect(), owner, at)?;
                    kept.extend(not_to_name);
                    found
                };
                if found.is_empty() {
                    continue;
                }
                is_settled |= self.is_for(&block, row, given)?;
                leads.found.extend(found);
            }
            if !is_settled {
                leads.missing.append(&mut hidden);
            }
            is_of_the_type |= is_settled && !fulfils;
        }
        if is_of_the_type && may_take_a_value(row, sought) {
            leads.found.extend(self.of_every_contract(row, sought, at)?);
        }
        Ok(Own {
            is_open: !leads.found.is_empty() && !is_settled,
            leads,
            kept,
        })
    }

    /// The members of a type that the code at a place may name, and those that it may not, which are
    /// told with a doubt.
    fn by_reach(
        &self,
        members: Vec<Lead>,
        owner: &Arc<DeclarationRow>,
        at: &Spot,
    ) -> Result<(Vec<Lead>, Vec<Lead>), EngineError> {
        let (mut found, mut kept) = (Vec::new(), Vec::new());
        for mut lead in members {
            if self.may_name(&lead.row, owner, at)? {
                found.push(lead);
            } else {
                let detail = Some(lead.row.qualified.clone());
                lead.trail.gaps.push(at.gap(GapReason::NotStated, detail));
                kept.push(lead);
            }
        }
        Ok((found, kept))
    }

    /// The members of this name that a declaration holds directly. A name that is read and not
    /// called is that of a field when there is one. Behind the path of a type Rust has no fields.
    pub fn members_named(
        &self,
        holder: &DeclarationRow,
        sought: Member<'_>,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        if share_names(&holder.file.language) {
            return self.in_one_space(holder, sought);
        }
        let Member { name, wanted, of } = sought;
        let has_no_fields = wanted == Wanted::Value
            && of == Side::Class
            && holder.file.language == Language::rust();
        let fits = |wanted: Wanted| {
            move |member: &Declaration| {
                member.name == name
                    && wanted.admits(member.kind)
                    && !(has_no_fields && member.kind == DeclarationKind::Field)
            }
        };
        if wanted == Wanted::Value {
            let fields = self.lookups.members(holder, fits(Wanted::Field))?;
            if !fields.is_empty() {
                return Ok(fields);
            }
        }
        self.lookups.members(holder, fits(wanted))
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
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<bool, EngineError> {
        let own = self.own_member(row, None, row, sought, at)?;
        Ok(!own.leads.is_silent() || !own.kept.is_empty())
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
            let mut leads = self.type_named(&supertype.path, &at, Wanted::Type)?;
            // An object may take in what a module offers. What a type has that stands under a whole
            // module is not known.
            if supertype.role != SupertypeRole::Mixes
                && !std::mem::take(&mut leads.modules).is_empty()
                && leads.found.is_empty()
            {
                let detail = Some(supertype.path.written.clone());
                let gap = at.gap(GapReason::UnresolvedName, detail);
                leads.missing.push(Missing::of(gap));
            }
            for lead in &mut leads.found {
                lead.trail.by_name_of(&lead.row);
            }
            all.join(self.by_step(leads, StepKind::Supertype, &at));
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
        for lead in &mut leads.modules {
            let step = self.step(at, what, None, Origin::Declared);
            lead.trail = Trail::of(step).then(std::mem::take(&mut lead.trail));
        }
        leads
    }
}

impl Held {
    /// Says of each type that was passed over what leaves a doubt whether it is the one that stands
    /// there: another one could have the member, and would come before what is found further on.
    fn doubt_what_was_passed(&mut self) {
        for gap in self.passed.iter().flat_map(|lead| lead.trail.doubts()) {
            if self.leads.missing.iter().all(|known| known.gap != gap) {
                self.leads.missing.push(Missing::of(gap));
            }
        }
    }
}

pub(crate) fn start(row: &Arc<DeclarationRow>) -> Lead {
    Lead {
        row: Arc::clone(row),
        trail: Trail::default(),
    }
}

/// The member that is looked for of each type above that is not here: it is known by the name that it
/// has there.
fn elsewhere(missing: Vec<Missing>, sought: Member<'_>) -> impl Iterator<Item = Missing> + use<'_> {
    let missing = missing.into_iter();
    missing.map(move |one| one.with_member(sought.name))
}

/// Whether a member is taken of the class that was called or whose object runs, which may be one below
/// the class of the text.
fn is_the_called_class(receiver: &Term) -> bool {
    matches!(&receiver.kind, TermKind::Class(of) if of.kind == TermKind::This)
}

/// The same finds at the end of a way.
fn behind(found: Vec<Lead>, way: &Trail) -> impl Iterator<Item = Lead> + use<'_> {
    found.into_iter().map(move |lead| Lead {
        trail: way.clone().then(lead.trail),
        row: lead.row,
    })
}

/// Whether the program ends at what a type has of a name, because the place may not name it. In Rust
/// the search goes on past it, and the other languages keep nothing from a running program.
fn is_refused(row: &DeclarationRow, own: &Own) -> bool {
    row.file.language == Language::php() && own.leads.found.is_empty() && !own.kept.is_empty()
}

/// Whether a method of a contract may come before the one that the type has itself. In Rust one that
/// takes its object as a value does so where the other takes it by reference, and the text of neither
/// is told. A path through the type means what the type has itself.
fn may_take_a_value(row: &DeclarationRow, sought: Member<'_>) -> bool {
    row.file.language == Language::rust()
        && !is_contract(row.declaration.kind)
        && sought.of == Side::Object
        && sought.wanted == Wanted::CalledMember
}

/// Whether a member is what runs when a value is called in Python.
fn is_the_call(name: &str, at: &Spot) -> bool {
    name == "__call__" && at.file.language == Language::python()
}

/// Whether a value is called at a place without a word of the member that runs.
fn calls_the_value(name: &str, at: &Spot) -> bool {
    is_the_call(name, at) && !is_written(name, at)
}

/// Whether the name of a member is written at the place that takes it. Where it is not, the place is
/// that of something else, which is not as long.
fn is_written(name: &str, at: &Spot) -> bool {
    usize::try_from(at.site.span.len()).is_ok_and(|length| length == name.len())
}

pub(crate) fn too_large(at: &Spot) -> Missing {
    Missing::of(at.gap(GapReason::TermTooLarge, None))
}
