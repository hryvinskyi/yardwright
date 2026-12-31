//! What a known type has of a name that its own text does not give it, and when it is known that
//! nothing here does.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::{DeclarationKind, NamePath};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::Language;
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};
use yw_code_model::terms::{Origin, TermKind};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::modules::declared_here;
use crate::shadows::{Member, Side};
use crate::trail::{Lead, Leads, Missing, Trail};
use crate::using::Taken;
use crate::values::{Foreign, ValueKind};
use crate::wanted::{Wanted, is_contract, is_type};

/// The types of languages that say nothing of what a value is, so that it may be one of ours.
const LOOSE: [&str; 14] = [
    "Any", "Callable", "Function", "Object", "any", "callable", "iterable", "mixed", "object",
    "self", "static", "type", "unknown", "{}",
];

/// The contract by which a value in Rust has the members of what it stands for.
const DEREF: &str = "Deref";

/// The members of one name, each with what holds it.
struct Holders {
    rows: Vec<(Arc<DeclarationRow>, Arc<DeclarationRow>)>,
    /// Whether there are more of the name than were looked at.
    is_cut: bool,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    fn holders_of(&self, sought: Member<'_>) -> Result<Holders, EngineError> {
        let members = self.lookups.named(sought.name, |row| {
            row.declaration.container.is_some() && sought.wanted.may_mean(row)
        })?;
        let mut rows = Vec::new();
        for member in members.rows {
            let holder = member.declaration.container.map(|local| SymbolId {
                local,
                ..member.id()
            });
            if let Some(id) = holder
                && let Some(holder) = self.lookups.declaration(id)?
            {
                rows.push((member, holder));
            }
        }
        Ok(Holders {
            rows,
            is_cut: members.cut,
        })
    }

    /// The blocks with a member of this name that call the type by another name which is declared
    /// for it.
    pub fn blocks_by_alias(
        &self,
        row: &DeclarationRow,
        sought: Member<'_>,
        fulfils: bool,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let own = self.names_of(row)?;
        let mut blocks: Vec<Arc<DeclarationRow>> = Vec::new();
        for (_, holder) in self.holders_of(sought)?.rows {
            let is_one = holder.declaration.contract.is_some() == fulfils
                && blocks.iter().all(|known| known.id() != holder.id());
            let Some(target) = holder.declaration.target.as_ref().filter(|_| is_one) else {
                continue;
            };
            let target = target.name();
            let is_alias = |row: &DeclarationRow| row.declaration.kind == DeclarationKind::Alias;
            if !own.contains(target) && !self.lookups.named(target, is_alias)?.rows.is_empty() {
                blocks.push(holder);
            }
        }
        Ok(blocks)
    }

    /// The same leads where each other name of a type is replaced by what it stands for.
    pub fn types_behind(&self, leads: Leads, at: &Spot) -> Result<Leads, EngineError> {
        let mut types = Leads {
            missing: leads.missing,
            modules: leads.modules,
            ..Leads::default()
        };
        for lead in leads.found {
            if lead.row.declaration.kind != DeclarationKind::Alias {
                types.found.push(lead);
                continue;
            }
            for value in self.named_by(&lead.row, None, at)? {
                types
                    .missing
                    .extend(value.kind.gap().cloned().map(Missing::of));
                let rows = value.kind.declared().into_iter();
                types.found.extend(rows.map(|of| Lead {
                    row: Arc::clone(&of.row),
                    trail: lead.trail.clone().then(value.trail.clone()),
                }));
            }
        }
        Ok(types)
    }

    /// What blocks give to every type that fits them, where the place may bring their contracts in.
    /// Whether the type fits is not looked at, and neither is whether the file does bring them in.
    pub fn given_to_every(&self, sought: Member<'_>, at: &Spot) -> Result<Leads, EngineError> {
        let mut leads = Leads::default();
        for (member, holder) in self.holders_of(sought)?.rows {
            if is_for_every(&holder) {
                if self.may_use(&holder, at)? {
                    leads.found.push(self.by_block(&holder, member, at));
                }
            } else if is_contract(holder.declaration.kind) && self.may_bring_in(&holder, at)? {
                for block in self.blocks_for_every(&holder)? {
                    if self.members_named(&block, sought)?.is_empty() {
                        let member = Arc::clone(&member);
                        leads.found.push(self.by_block(&block, member, at));
                    }
                }
            }
        }
        Ok(leads)
    }

    /// Whether the contract of a block may be brought in at a place. One that is not surely known may.
    fn may_use(&self, block: &DeclarationRow, at: &Spot) -> Result<bool, EngineError> {
        let Some(contract) = &block.declaration.contract else {
            return Ok(true);
        };
        let leads = self.lead(contract, &Spot::of_declaration(block), Wanted::Type)?;
        if leads.found.is_empty() || !leads.missing.is_empty() {
            return Ok(true);
        }
        for lead in &leads.found {
            if !lead.trail.is_firm() || self.may_bring_in(&lead.row, at)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The blocks that fulfil a contract for every type.
    fn blocks_for_every(
        &self,
        contract: &DeclarationRow,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let mut all: Vec<Arc<DeclarationRow>> = Vec::new();
        for name in self.names_of(contract)? {
            let names_it = |path: &NamePath| path.may_lead_to(&name);
            let blocks = self
                .lookups
                .implementations(&name, |block| block.contract.as_ref().is_some_and(names_it))?;
            for block in blocks {
                let Some(path) = &block.declaration.contract else {
                    continue;
                };
                if !is_for_every(&block) || all.iter().any(|known| known.id() == block.id()) {
                    continue;
                }
                let leads = self.lead(path, &Spot::of_declaration(&block), Wanted::Type)?;
                if leads
                    .found
                    .iter()
                    .any(|lead| lead.row.id() == contract.id())
                {
                    all.push(block);
                }
            }
        }
        Ok(all)
    }

    /// A member that a block gives to a type which may have one of its own, or may not fit.
    fn by_block(&self, block: &DeclarationRow, member: Arc<DeclarationRow>, at: &Spot) -> Lead {
        let lead = declared_here(member);
        Lead {
            row: lead.row,
            trail: self.way_by_block(block, at).then(lead.trail),
        }
    }

    /// The way through a block of which it is not known whether the type fits it.
    pub fn way_by_block(&self, block: &DeclarationRow, at: &Spot) -> Trail {
        let stated = Spot::of_declaration(block);
        let what = StepKind::Implementation;
        let mut trail = Trail::of(self.step(&stated, what, Some(block), Origin::Declared));
        trail.through(block);
        trail.gaps.push(at.gap(GapReason::NotStated, None));
        trail
    }

    /// Where a member leads that is taken of a type which the graph does not hold, and which the
    /// value has for certain or perhaps.
    pub fn member_of_foreign(
        &self,
        of: &Foreign,
        taken: Taken<'_>,
        is_certain: bool,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        let Taken { name, wanted, .. } = taken;
        let sought = Member {
            name,
            wanted,
            of: Side::Object,
        };
        let is_outside = |missing: &Missing| missing.gap.reason == GapReason::ExternalPackage;
        if let Some(missing) = of.missing.as_ref().filter(|one| !is_outside(one)) {
            return Ok(Leads::lacking(missing.clone().with_member(name)));
        }
        let mut leads = self.given_by_blocks(of, sought, at)?;
        leads.join(self.given_to_every(sought, at)?);
        let is_silent = leads.found.is_empty() && leads.missing.is_empty();
        let is_told = of.missing.as_ref().is_some_and(|one| one.outside.is_some());
        let hands_on = is_silent && self.may_hand_on(of, taken, at)?;
        let is_closed = is_silent && is_certain && !hands_on && !is_for_a_type(wanted);
        if is_closed && !is_told && !self.may_be_ours(of, sought)? {
            let detail = Some(format!("{}::{name}", of.written));
            let gap = at.gap(GapReason::MemberNotHere, detail);
            return Ok(Leads::lacking(Missing::of(gap)));
        }
        if let Some(missing) = &of.missing {
            let mut missing = missing.clone().with_member(name);
            missing.outside = missing.outside.filter(|_| !hands_on);
            leads.missing.push(missing);
        } else if is_silent {
            let detail = Some(format!("{}::{name}", of.written));
            let gap = at.gap(GapReason::UnresolvedName, detail);
            leads.missing.push(Missing::of(gap));
        }
        Ok(leads)
    }

    /// Whether a type that is not here is one of others of which one may have the member. A pointer
    /// or a guard gives the members of what it holds as its own.
    fn may_hand_on(&self, of: &Foreign, taken: Taken<'_>, at: &Spot) -> Result<bool, EngineError> {
        let Some(given) = &of.given else {
            return Ok(false);
        };
        let is_elsewhere = |missing: &Missing| {
            missing.gap.reason == GapReason::MemberNotHere || missing.outside.is_some()
        };
        for argument in &given.arguments {
            for value in self.evaluate(argument, &given.setting)? {
                if matches!(value.kind, ValueKind::Null) {
                    continue;
                }
                let Some(leads) = self.deeper(|| self.member(&value, taken, at)) else {
                    return Ok(true);
                };
                let leads = leads?;
                if !leads.leads_nowhere() || !leads.missing.iter().all(is_elsewhere) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// What blocks here give to a type that is not here, themselves or by the contract that they
    /// fulfil.
    fn given_by_blocks(
        &self,
        of: &Foreign,
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        let mut leads = Leads::default();
        for block in self.blocks_of_foreign(of)? {
            let members = self.members_named(&block, sought)?;
            let has_it = !members.is_empty();
            let own = members.into_iter();
            leads
                .found
                .extend(own.map(|member| self.by_block(&block, member, at)));
            if let Some(contract) = block.declaration.contract.as_ref().filter(|_| !has_it) {
                let contracts = self.lead(contract, &Spot::of_declaration(&block), Wanted::Type)?;
                let promised = self.promised_by(contracts, sought, at)?;
                let promised = promised.found.into_iter();
                leads
                    .found
                    .extend(promised.map(|lead| self.by_block(&block, lead.row, at)));
            }
        }
        Ok(leads)
    }

    /// The blocks here of a type that is not here.
    pub fn blocks_of_foreign(&self, of: &Foreign) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let named = self.lookups.implementations(&of.written, |block| {
            let target = block.target.as_ref();
            target.is_some_and(|target| target.may_lead_to(&of.written))
        })?;
        let mut blocks = Vec::new();
        for block in named {
            if !is_for_every(&block) && self.is_block_of(&block, of)? {
                blocks.push(block);
            }
        }
        Ok(blocks)
    }

    /// Whether a block is one of a type that is not here.
    fn is_block_of(&self, block: &DeclarationRow, of: &Foreign) -> Result<bool, EngineError> {
        let Some(target) = &block.declaration.target else {
            return Ok(false);
        };
        let Some(missing) = &of.missing else {
            return Ok(target.candidates.is_empty());
        };
        if target.candidates.is_empty() {
            return Ok(false);
        }
        let leads = self.lead(target, &Spot::of_declaration(block), Wanted::Type)?;
        let is_same = |one: &Missing| one.is_the_same_as(missing);
        Ok(leads.found.is_empty() && leads.missing.iter().any(is_same))
    }

    /// Whether a value of a type that is not here may have a member that something here declares.
    fn may_be_ours(&self, of: &Foreign, sought: Member<'_>) -> Result<bool, EngineError> {
        let is_declared = |row: &DeclarationRow| {
            is_type(row.declaration.kind) || row.declaration.kind == DeclarationKind::Alias
        };
        if LOOSE.contains(&of.written.as_str()) {
            return Ok(true);
        }
        if of.missing.is_none()
            && !self
                .lookups
                .named(&of.written, is_declared)?
                .rows
                .is_empty()
        {
            return Ok(true);
        }
        let holders = self.holders_of(sought)?;
        Ok(holders.may_be_promised()
            || (!holders.rows.is_empty() && !self.lookups.subtypes(&of.written)?.is_empty()))
    }

    /// Why a type that is declared here is not found to have a member. `passed` are the types that
    /// were looked at for it, the type itself among them. A type may stand below another one in more
    /// ways than as its member, so that of a type it is never known that there is none.
    pub fn why_it_lacks(
        &self,
        row: &Arc<DeclarationRow>,
        passed: &[Lead],
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<Missing, EngineError> {
        let detail = Some(format!("{}::{}", row.qualified, sought.name));
        for lead in passed {
            let module = &lead.row.declaration.module;
            if let Some(gap) = self.lookups.hides(&lead.row.file, module)? {
                return Ok(Missing::of(Gap { detail, ..gap }));
            }
        }
        if is_for_a_type(sought.wanted) {
            return Ok(Missing::of(at.gap(GapReason::UnresolvedName, detail)));
        }
        let holders = self.holders_of(sought)?;
        let is_of_a_variant = |holder: &DeclarationRow| {
            holder.file.id == row.file.id
                && holder.declaration.container == Some(row.declaration.id)
        };
        let may_have_it = holders.may_be_promised()
            || holders
                .rows
                .iter()
                .any(|(_, holder)| is_of_a_variant(holder))
            || (!holders.rows.is_empty()
                && (self.stands_for_another(passed)? || self.is_given_below(row, sought, at)?));
        let reason = if may_have_it {
            GapReason::UnresolvedName
        } else {
            GapReason::MemberNotHere
        };
        Ok(Missing::of(at.gap(reason, detail)))
    }

    /// Whether one of some types hands on the members of what it stands for, as a pointer or a guard
    /// does by a contract of the standard library.
    fn stands_for_another(&self, types: &[Lead]) -> Result<bool, EngineError> {
        for lead in types {
            if lead.row.file.language != Language::rust() {
                continue;
            }
            for block in self.blocks_of(&lead.row, true)? {
                let contract = block.declaration.contract.as_ref();
                let Some(contract) = contract.filter(|contract| contract.may_lead_to(DEREF)) else {
                    continue;
                };
                let leads = self.lead(contract, &Spot::of_declaration(&block), Wanted::Type)?;
                if leads.found.is_empty() && self.way_from_block(&lead.row, &block)?.is_some() {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Whether a type that stands under another one has a member, or perhaps does. An object of the
    /// upper type may be one of the lower one.
    fn is_given_below(
        &self,
        row: &Arc<DeclarationRow>,
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<bool, EngineError> {
        let mut seen = BTreeSet::from([row.id()]);
        let mut waiting = VecDeque::from([Arc::clone(row)]);
        while let Some(above) = waiting.pop_front() {
            for below in self.directly_below(&above)? {
                let Some(below) = below.row else {
                    return Ok(true);
                };
                if !seen.insert(below.id()) {
                    continue;
                }
                if !self.takes_a_step() || self.may_have_itself(&below, sought, at)? {
                    return Ok(true);
                }
                waiting.push_back(below);
            }
        }
        Ok(false)
    }
}

impl Holders {
    /// Whether a contract has the name, which something may fulfil that is not seen, or whether not
    /// all of the name were looked at.
    fn may_be_promised(&self) -> bool {
        let mut holders = self.rows.iter().map(|(_, holder)| holder);
        self.is_cut || holders.any(|holder| is_contract(holder.declaration.kind))
    }
}

/// Whether a member is looked for where only a type can stand.
const fn is_for_a_type(wanted: Wanted) -> bool {
    match wanted {
        Wanted::Type | Wanted::Holder => true,
        Wanted::Called
        | Wanted::CalledMember
        | Wanted::Field
        | Wanted::Value
        | Wanted::Macro
        | Wanted::Anything => false,
    }
}

/// Whether a block gives its members to every type that fits it, and not to one.
fn is_for_every(block: &DeclarationRow) -> bool {
    let declaration = &block.declaration;
    declaration.kind == DeclarationKind::Implementation
        && matches!(declaration.result.kind, TermKind::Parameter { .. })
}
