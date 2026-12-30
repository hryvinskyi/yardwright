//! What a definition may run in place of.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use yw_code_model::facts::SupertypeRole;
use yw_code_model::reader::{DeclarationRow, GraphReader, ReferenceRow, SymbolId};

use crate::engine::Engine;
use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::implementations::{is_member_to_fulfil, is_named_by};
use crate::shadows::{Member, Side};
use crate::wanted::{Wanted, is_contract, is_type};

/// Every way in which one type can stand under another.
const ALL_ROLES: [SupertypeRole; 3] = [
    SupertypeRole::Extends,
    SupertypeRole::Implements,
    SupertypeRole::Mixes,
];

/// The types above a definition, each with the repository that it is of. The way up begins at the
/// types and blocks through which the definition stands under others, and `step` leads from one of
/// them to all that are directly above it.
pub(crate) fn types_above<M: Copy + Ord>(
    row: &DeclarationRow,
    begin: Vec<(M, Arc<DeclarationRow>)>,
    mut step: impl FnMut(M, &Arc<DeclarationRow>) -> Result<Vec<(M, Arc<DeclarationRow>)>, EngineError>,
) -> Result<Vec<(M, Arc<DeclarationRow>)>, EngineError> {
    // A type fulfils what a block of it names, and nothing above that.
    let goes_on = !is_type(row.declaration.kind);
    let mut seen: BTreeSet<(M, SymbolId)> = begin.iter().map(|(at, one)| (*at, one.id())).collect();
    let mut waiting = VecDeque::from(begin);
    let mut all = BTreeMap::new();
    while let Some((member, stands)) = waiting.pop_front() {
        for (member, above) in step(member, &stands)? {
            let key = (member, above.id());
            if goes_on && seen.insert(key) {
                waiting.push_back((member, Arc::clone(&above)));
            }
            all.insert(key, above);
        }
    }
    let all = all.into_iter();
    Ok(all.map(|((member, _), above)| (member, above)).collect())
}

impl<R: GraphReader + ?Sized> Engine<'_, R> {
    /// The definitions above a definition in whose place it may stand, in the order of their
    /// addresses: for a member, those of its name in the types above the ones that have it; for a
    /// type, the contracts that blocks fulfil for it. Whether it does stand in the place of one is
    /// for what goes down from that one to say.
    pub(crate) fn contracts_above(
        &self,
        row: &Arc<DeclarationRow>,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let begin = self.standing_with(row)?.into_iter();
        let above = types_above(row, begin.map(|one| ((), one)).collect(), |(), stands| {
            let question = self.question();
            let mut all = Vec::new();
            for one in question.naming_above(stands)? {
                let named = question.named_above(&one)?.into_iter();
                all.extend(named.map(|above| ((), above)));
            }
            Ok(all)
        })?;
        let mut found = BTreeMap::new();
        for ((), above) in above {
            let question = self.question();
            for one in question.replaced_in(&above, row)? {
                if one.id() != row.id() {
                    found.insert(question.address(&one), one);
                }
            }
        }
        Ok(found.into_values().collect())
    }

    /// The types and blocks through which a definition may stand in the place of another one: for a
    /// member, the types that have it, or its block where that says of which contract it is; for a
    /// type, the blocks that fulfil contracts for it.
    pub(crate) fn standing_with(
        &self,
        row: &Arc<DeclarationRow>,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        if is_type(row.declaration.kind) {
            return self.question().blocks_fulfilling(row);
        }
        if !is_member_to_fulfil(row) {
            return Ok(Vec::new());
        }
        let Some(holder) = row.declaration.container else {
            return Ok(Vec::new());
        };
        let holder = self.question().lookups.declaration(SymbolId {
            file: row.file.id,
            local: holder,
        })?;
        match holder {
            Some(block) if block.declaration.contract.is_some() => Ok(vec![block]),
            Some(holder) => self.types_with(&holder),
            None => Ok(Vec::new()),
        }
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

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// The declarations that name what a type stands under: the type and the blocks that fulfil
    /// contracts for it. A block that names a contract does so alone.
    pub fn naming_above(
        &self,
        row: &Arc<DeclarationRow>,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let mut all = vec![Arc::clone(row)];
        if row.declaration.contract.is_none() {
            all.extend(self.blocks_fulfilling(row)?);
        }
        Ok(all)
    }

    /// The types of this repository that a type or a block names as those it stands under.
    pub fn named_above(
        &self,
        row: &DeclarationRow,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let leads = match &row.declaration.contract {
            Some(contract) => self.lead(contract, &Spot::of_declaration(row), Wanted::Type)?,
            None => self.above(row, &ALL_ROLES)?,
        };
        Ok(leads.found.into_iter().map(|lead| lead.row).collect())
    }

    /// The places at which a type or a block names those that it stands under.
    pub fn places_above(&self, row: &DeclarationRow) -> Result<Vec<ReferenceRow>, EngineError> {
        let stated = &row.declaration;
        let mut places = self.lookups.references_from(row.id())?;
        places.retain(|place| {
            let above = stated.supertypes.iter().map(|above| &above.path);
            let mut above = above.chain(&stated.contract);
            above.any(|path| is_named_by(path, place))
        });
        Ok(places)
    }

    /// What of a type above a definition the definition may stand in the place of: the type itself
    /// for a type, and its members of the same name for a member.
    pub fn replaced_in(
        &self,
        above: &Arc<DeclarationRow>,
        row: &DeclarationRow,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        if is_type(row.declaration.kind) {
            return Ok(vec![Arc::clone(above)]);
        }
        // An object fulfils by its own members what a contract says of its values.
        let sides: &[Side] = match Side::of(&row.declaration) {
            Side::Object => &[Side::Object],
            Side::Class => &[Side::Class, Side::Object],
        };
        let mut all = Vec::new();
        for &of in sides {
            let sought = Member {
                name: &row.declaration.name,
                wanted: Wanted::CalledMember,
                of,
            };
            all.extend(self.members_named(above, sought)?);
        }
        Ok(all)
    }

    /// The blocks that fulfil contracts for a type.
    fn blocks_fulfilling(
        &self,
        row: &DeclarationRow,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let mut blocks = Vec::new();
        for block in self.blocks_of(row, true)? {
            if self.way_from_block(row, &block)?.is_some() {
                blocks.push(block);
            }
        }
        Ok(blocks)
    }
}
