//! What a definition may run in place of.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use yw_code_model::answer::Address;
use yw_code_model::facts::SupertypeRole;
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};

use crate::engine::Engine;
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::implementations::is_member_to_fulfil;
use crate::shadows::{Member, Side};
use crate::wanted::{Wanted, is_contract, is_type};

/// Every way in which one type can stand under another.
const ALL_ROLES: [SupertypeRole; 3] = [
    SupertypeRole::Extends,
    SupertypeRole::Implements,
    SupertypeRole::Mixes,
];

impl<R: GraphReader + ?Sized> Engine<'_, R> {
    /// The definitions above a definition in whose place it may stand, in the order of their
    /// addresses: for a member, those of its name in the types above the ones that have it; for a
    /// type, the contracts that blocks fulfil for it. Whether it does stand in the place of one is
    /// for what goes down from that one to say.
    pub(crate) fn contracts_above(
        &self,
        row: &Arc<DeclarationRow>,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let mut found = BTreeMap::new();
        if is_type(row.declaration.kind) {
            for lead in self.question().contracts_given(row)?.found {
                found.insert(self.question().address(&lead.row), lead.row);
            }
            return Ok(found.into_values().collect());
        }
        if !is_member_to_fulfil(row) {
            return Ok(Vec::new());
        }
        // An object fulfils by its own members what a contract says of its values.
        let sides: &[Side] = match Side::of(&row.declaration) {
            Side::Object => &[Side::Object],
            Side::Class => &[Side::Class, Side::Object],
        };
        for above in self.types_above(row)? {
            let question = self.question();
            for &of in sides {
                let sought = Member {
                    name: &row.declaration.name,
                    wanted: Wanted::CalledMember,
                    of,
                };
                for member in question.members_named(&above, sought)? {
                    if member.id() != row.id() {
                        found.insert(question.address(&member), member);
                    }
                }
            }
        }
        Ok(found.into_values().collect())
    }

    /// The types above those that have a member.
    fn types_above(
        &self,
        method: &DeclarationRow,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let Some(holder) = method.declaration.container else {
            return Ok(Vec::new());
        };
        let holder = self.question().lookups.declaration(SymbolId {
            file: method.file.id,
            local: holder,
        })?;
        let Some(holder) = holder else {
            return Ok(Vec::new());
        };
        let mut above: BTreeMap<Address, Arc<DeclarationRow>> = BTreeMap::new();
        let mut waiting = VecDeque::new();
        if let Some(contract) = &holder.declaration.contract {
            // The block says itself which contract its methods are of.
            let question = self.question();
            let leads = question.lead(contract, &Spot::of_declaration(&holder), Wanted::Type)?;
            for lead in leads.found {
                above.insert(question.address(&lead.row), Arc::clone(&lead.row));
                waiting.push_back(lead.row);
            }
        } else {
            waiting.extend(self.types_with(&holder)?);
        }
        let mut seen: BTreeSet<SymbolId> = waiting.iter().map(|row| row.id()).collect();
        while let Some(row) = waiting.pop_front() {
            let question = self.question();
            let mut leads = question.above(&row, &ALL_ROLES)?;
            leads.join(question.contracts_given(&row)?);
            for lead in leads.found {
                if seen.insert(lead.row.id()) {
                    waiting.push_back(Arc::clone(&lead.row));
                }
                above.insert(question.address(&lead.row), lead.row);
            }
        }
        Ok(above.into_values().collect())
    }

    /// The types that have the members of a type or of a block of one: a type that stands under it
    /// takes them over, and may fulfil by them a contract that the first one knows nothing of.
    fn types_with(
        &self,
        holder: &Arc<DeclarationRow>,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let question = self.question();
        let first = match &holder.declaration.target {
            Some(target) => {
                let leads = question.lead(target, &Spot::of_declaration(holder), Wanted::Type)?;
                leads.found.into_iter().map(|lead| lead.row).collect()
            }
            None => vec![Arc::clone(holder)],
        };
        let mut seen = BTreeSet::new();
        let mut waiting = VecDeque::from(first);
        let mut all = Vec::new();
        while let Some(row) = waiting.pop_front() {
            if !seen.insert(row.id()) {
                continue;
            }
            if !is_contract(row.declaration.kind) {
                let below = self.question().directly_below(&row)?;
                waiting.extend(below.into_iter().filter_map(|below| below.row));
            }
            all.push(row);
        }
        Ok(all)
    }
}
