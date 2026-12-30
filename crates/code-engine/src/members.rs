//! Which declaration the member of a type is.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::{Declaration, SupertypeRole};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};
use yw_code_model::terms::Origin;

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::linear::Order;
use crate::modules::{Followed, Sees, Sought, declared_here, share_names};
use crate::shadows::{Member, Side};
use crate::trail::{Lead, Leads, Missing, Trail};
use crate::using::Taken;
use crate::values::{DeclaredType, Foreign, Given, Value, ValueKind};
use crate::wanted::Wanted;

/// What a type holds of a name by itself and by what it extends, without what it only promises.
pub(crate) struct Held {
    pub leads: Leads,
    /// The types that were looked at and do not surely have it, each with the way to it.
    passed: Vec<Lead>,
    /// Whether a type has some of the finds only for arguments that may be others than its own, or
    /// only when its code gave them, so that what comes later may be meant.
    is_open: bool,
}

/// What a type has of a name by itself.
struct Own {
    leads: Leads,
    /// Whether it has them only for arguments that may be others than its own, or when its code
    /// gave them.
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
        let of_side = |of: Side| Member { name, wanted, of };
        let is_certain = value.trail.is_certain();
        let mut leads = match &value.kind {
            ValueKind::Instance(of) => self.nearest_of(of, of_side(Side::Object), at)?,
            ValueKind::Itself(of) => self.nearest_of(of, of_side(Side::Class), at)?,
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
        if !leads.found.is_empty() && !held.is_open {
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
        for lead in &held.passed {
            if self.lookups.registers_members(&lead.row)? {
                let detail = Some(format!("{}::{}", of.row.qualified, sought.name));
                let gap = at.gap(GapReason::DynamicRegistration, detail);
                return Ok(Leads::lacking(Missing::of(gap)));
            }
        }
        leads.found = self.given_to_every(sought, at)?.found;
        if leads.is_silent() {
            let missing = self.why_it_lacks(&of.row, &held.passed, sought, at)?;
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
        sought: Member<'_>,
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
            let own = self.own_member(&branch.row, given, sought)?;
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
            let mixed = self.mixed_in(&branch, sought, &mut seen, &mut held, at)?;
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
            let own = self.own_member(&mixin.row, None, sought)?;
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
        sought: Member<'_>,
    ) -> Result<Own, EngineError> {
        let mut leads = Leads {
            found: self
                .members_named(row, sought)?
                .into_iter()
                .map(declared_here)
                .collect(),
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

    /// The members of this name that a declaration holds directly. A name that is read and not
    /// called is that of a field when there is one.
    pub fn members_named(
        &self,
        holder: &DeclarationRow,
        sought: Member<'_>,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        if share_names(&holder.file.language) {
            return self.in_one_space(holder, sought);
        }
        let Member { name, wanted, .. } = sought;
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
    ) -> Result<bool, EngineError> {
        Ok(!self.own_member(row, None, sought)?.leads.is_silent())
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
            let mut leads = self.lead(&supertype.path, &at, Wanted::Type)?;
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
        leads
    }
}

pub(crate) fn start(row: &Arc<DeclarationRow>) -> Lead {
    Lead {
        row: Arc::clone(row),
        trail: Trail::default(),
    }
}

pub(crate) fn too_large(at: &Spot) -> Missing {
    Missing::of(at.gap(GapReason::TermTooLarge, None))
}
