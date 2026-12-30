//! What a type has of a name by the contracts that blocks fulfil for it.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::Language;
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};

use super::{behind, may_take_a_value, start};
use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::modules::declared_here;
use crate::shadows::{Member, Side};
use crate::trail::{Lead, Leads, Missing, Trail};
use crate::types::container_of;
use crate::using::Taken;
use crate::values::{DeclaredType, Foreign, Value, ValueKind};
use crate::wanted::{Wanted, is_contract};

/// A block that fulfils a contract for a type, and the way from it to the type.
struct Fulfilment {
    block: Arc<DeclarationRow>,
    way: Trail,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// Where a member of a contract leads for a type that is seen as that contract: what a block of
    /// the two has, or else what the contract itself says.
    pub(super) fn member_by_contract(
        &self,
        of: &ValueKind,
        contract: &Value,
        taken: Taken<'_>,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        let Taken { name, wanted, .. } = taken;
        let sought = |of: Side| Member { name, wanted, of };
        let (sought, blocks) = match of {
            ValueKind::Instance(of) => {
                let sought = sought(Side::Object);
                (sought, self.fulfilments_for(of, sought, at)?)
            }
            ValueKind::Itself(of) => {
                let sought = sought(Side::Class);
                (sought, self.fulfilments_for(of, sought, at)?)
            }
            ValueKind::Foreign(of) => (sought(Side::Object), self.fulfilments_of_foreign(of, at)?),
            ValueKind::Null
            | ValueKind::Builtin(_)
            | ValueKind::Module(_)
            | ValueKind::Function { .. }
            | ValueKind::All(_)
            | ValueKind::Unknown(_) => (sought(Side::Object), Vec::new()),
        };
        let mut leads = Leads::default();
        for Fulfilment { block, way } in blocks {
            let members = self.members_named(&block, sought)?;
            if members.is_empty() {
                continue;
            }
            if let Some(to_contract) = self.way_to_contract(&block, contract)? {
                let way = way.then(to_contract);
                let members = members.into_iter().map(declared_here).collect();
                leads.found.extend(behind(members, &way));
            }
        }
        if !leads.found.is_empty() {
            return Ok(leads);
        }
        let unresolved = || {
            let detail = format!("{}::{name}", contract.kind.name());
            Missing::of(at.gap(GapReason::UnresolvedName, Some(detail)))
        };
        match &contract.kind {
            ValueKind::Instance(of) => {
                let itself = Leads {
                    found: vec![Lead {
                        row: Arc::clone(&of.row),
                        trail: contract.trail.clone(),
                    }],
                    ..Leads::default()
                };
                let mut leads = self.promised_by(itself, sought, at)?;
                if leads.is_silent() {
                    let passed = [start(&of.row)];
                    let missing = self.why_it_lacks(&of.row, &passed, sought, at)?;
                    leads.missing.push(missing);
                }
                Ok(leads)
            }
            ValueKind::Foreign(Foreign { missing, .. }) => {
                let missing = missing.clone().map(|missing| missing.with_member(name));
                Ok(Leads::lacking(missing.unwrap_or_else(unresolved)))
            }
            ValueKind::Unknown(gap) => Ok(Leads::lacking(Missing::of(Gap::clone(gap)))),
            ValueKind::Null
            | ValueKind::Builtin(_)
            | ValueKind::Itself(_)
            | ValueKind::Module(_)
            | ValueKind::Function { .. }
            | ValueKind::All(_) => Ok(Leads::lacking(unresolved())),
        }
    }

    /// Everything that the contracts of a type have under a name: a block what it writes itself, and
    /// the contract what the block leaves to it.
    pub(super) fn of_every_contract(
        &self,
        row: &Arc<DeclarationRow>,
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<Vec<Lead>, EngineError> {
        let mut found = Vec::new();
        for Fulfilment { block, way } in self.fulfilments(row, sought)? {
            let members = self.members_named(&block, sought)?;
            if !members.is_empty() {
                let members = members.into_iter().map(declared_here).collect();
                found.extend(behind(members, &way));
                continue;
            }
            if let Some(contract) = &block.declaration.contract {
                let contracts = self.lead(contract, &Spot::of_declaration(&block), Wanted::Type)?;
                let promised = self.promised_by(contracts.behind(&way), sought, at)?;
                found.extend(promised.found);
            }
        }
        Ok(found)
    }

    /// Whether what a block gives to every type may be meant beside what was found for a type in
    /// Rust: a method that takes the object as a value, or that of another contract, which the place
    /// may have brought in and not the one that was found.
    pub(super) fn may_be_given_to_every(
        &self,
        row: &DeclarationRow,
        found: &[Lead],
        sought: Member<'_>,
    ) -> Result<bool, EngineError> {
        if found.is_empty()
            || row.file.language != Language::rust()
            || is_contract(row.declaration.kind)
        {
            return Ok(false);
        }
        if may_take_a_value(row, sought) {
            return Ok(true);
        }
        for lead in found {
            let Some(holder) = container_of(&lead.row) else {
                return Ok(false);
            };
            let holder = self.lookups.declaration(holder)?;
            let is_by_contract = holder.is_some_and(|holder| {
                holder.declaration.contract.is_some() || is_contract(holder.declaration.kind)
            });
            if !is_by_contract {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// What blocks give to every type beside those of the type itself. Two blocks never fulfil one
    /// contract for one type, so where a block of the type surely does, the other is not for it. A
    /// contract with parameters is another one for each argument.
    pub(super) fn given_beside(
        &self,
        of: &DeclaredType,
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<Vec<Lead>, EngineError> {
        let given = self.given_to_every(sought, at)?.found;
        if given.is_empty() {
            return Ok(given);
        }
        let mut fulfilled = BTreeSet::new();
        for Fulfilment { block, way } in self.fulfilments_for(of, sought, at)? {
            if way.is_certain() {
                fulfilled.extend(self.plain_contracts_of(&block)?);
            }
        }
        let mut beside = Vec::new();
        for lead in given {
            let holder = container_of(&lead.row).map(|id| self.lookups.declaration(id));
            let contracts = match holder.transpose()?.flatten() {
                Some(holder) if is_contract(holder.declaration.kind) => {
                    BTreeSet::from([holder.id()])
                }
                Some(holder) => self.plain_contracts_of(&holder)?,
                None => BTreeSet::new(),
            };
            if contracts.is_empty() || !contracts.is_subset(&fulfilled) {
                beside.push(lead);
            }
        }
        Ok(beside)
    }

    /// The contract without parameters that a block fulfils under every condition.
    fn plain_contracts_of(
        &self,
        block: &DeclarationRow,
    ) -> Result<BTreeSet<SymbolId>, EngineError> {
        let Some(contract) = &block.declaration.contract else {
            return Ok(BTreeSet::new());
        };
        let leads = self.lead(contract, &Spot::of_declaration(block), Wanted::Type)?;
        let certain = leads
            .found
            .iter()
            .filter(|lead| lead.trail.is_certain() && lead.row.declaration.generics.is_empty());
        Ok(certain.map(|lead| lead.row.id()).collect())
    }

    fn fulfilments(
        &self,
        row: &DeclarationRow,
        sought: Member<'_>,
    ) -> Result<Vec<Fulfilment>, EngineError> {
        let mut blocks = self.blocks_of(row, true)?;
        for block in self.blocks_by_alias(row, sought, true)? {
            if blocks.iter().all(|known| known.id() != block.id()) {
                blocks.push(block);
            }
        }
        let mut all = Vec::new();
        for block in blocks {
            if let Some(way) = self.way_from_block(row, &block)? {
                all.push(Fulfilment { block, way });
            }
        }
        Ok(all)
    }

    /// The same for a type with what it was given, which a block may not fit.
    fn fulfilments_for(
        &self,
        of: &DeclaredType,
        sought: Member<'_>,
        at: &Spot,
    ) -> Result<Vec<Fulfilment>, EngineError> {
        let mut all = self.fulfilments(&of.row, sought)?;
        for Fulfilment { block, way } in &mut all {
            if !self.is_for(block, &of.row, of.given.as_ref())? {
                way.gaps.push(at.gap(GapReason::NotStated, None));
            }
        }
        Ok(all)
    }

    fn fulfilments_of_foreign(
        &self,
        of: &Foreign,
        at: &Spot,
    ) -> Result<Vec<Fulfilment>, EngineError> {
        let blocks = self.blocks_of_foreign(of)?.into_iter();
        let blocks = blocks.filter(|block| block.declaration.contract.is_some());
        Ok(blocks
            .map(|block| Fulfilment {
                way: self.way_by_block(&block, at),
                block,
            })
            .collect())
    }

    /// The way from a block to the contract that it fulfils; none when that is not surely this one.
    fn way_to_contract(
        &self,
        block: &DeclarationRow,
        contract: &Value,
    ) -> Result<Option<Trail>, EngineError> {
        let Some(path) = &block.declaration.contract else {
            return Ok(None);
        };
        let at = Spot::of_declaration(block);
        let leads = self.lead(path, &at, Wanted::Type)?;
        Ok(match &contract.kind {
            ValueKind::Instance(of) => leads.way_to(of.row.id(), &at),
            ValueKind::Foreign(Foreign {
                missing: Some(missing),
                ..
            }) => {
                let is_it = leads.found.is_empty()
                    && leads.missing.iter().any(|one| one.is_the_same_as(missing));
                is_it.then(Trail::default)
            }
            ValueKind::Foreign(_)
            | ValueKind::Null
            | ValueKind::Builtin(_)
            | ValueKind::Itself(_)
            | ValueKind::Module(_)
            | ValueKind::Function { .. }
            | ValueKind::All(_)
            | ValueKind::Unknown(_) => None,
        })
    }
}
