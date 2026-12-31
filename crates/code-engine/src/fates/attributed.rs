//! The macros that stand at a type or at a block of it now and did not stand there before.
//!
//! Such a macro can give the type members that no text has. One that only fulfils the contract of its own
//! name gives those of that contract and no others.

use std::collections::BTreeMap;
use std::sync::Arc;

use yw_code_model::facts::Attribute;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};

use super::changed::{ChangedFiles, Holder, Lost};
use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::modules::share_modules;
use crate::pairing::Pairing;

/// A declaration of the new state with the macros that are new at it.
pub(super) struct Attributed {
    row: Arc<DeclarationRow>,
    new: Vec<Attribute>,
}

/// Every declaration with such a macro. Only a file that changed can have one.
pub(super) fn in_changed_files<R: GraphReader + ?Sized>(
    after: &Evaluation<'_, R>,
    changed: &ChangedFiles<'_, '_, R>,
    pairing: &Pairing,
) -> Result<Vec<Attributed>, EngineError> {
    let pairs = pairing.pairs.values();
    let before: BTreeMap<SymbolId, _> = pairs.map(|(old, new)| (new.id(), old)).collect();
    let mut all = Vec::new();
    for file in changed.read()? {
        for row in after.lookups.declared_in(file)? {
            let old = before.get(&row.id());
            let is_new =
                |one: &&Attribute| old.is_none_or(|old| !old.declaration.attributes.contains(one));
            let new: Vec<Attribute> = row
                .declaration
                .attributes
                .iter()
                .filter(is_new)
                .cloned()
                .collect();
            if !new.is_empty() {
                all.push(Attributed { row, new });
            }
        }
    }
    Ok(all)
}

/// Those of these macros that may give a type what it lost.
pub(super) fn may_give<R: GraphReader + ?Sized>(
    all: &[Attributed],
    lost: &Lost,
    changed: &ChangedFiles<'_, '_, R>,
) -> Result<Vec<Gap>, EngineError> {
    if all.is_empty() {
        return Ok(Vec::new());
    }
    let holders = changed.names_of(&lost.holder)?;
    let may_give = |one: &&Attributed| {
        holders.contains(&one.row.declaration.name)
            && share_modules(&one.row.file.language, &lost.language)
            && one
                .new
                .iter()
                .any(|own| !own.only_fulfils || fulfils(own, &lost.holder))
    };
    let giving = all.iter().filter(may_give);
    let gaps = giving.map(|one| Spot::of_declaration(&one.row).gap(GapReason::MacroCall, None));
    Ok(gaps.collect())
}

/// Whether a macro fulfils the contract by its name for which the lost member stood in a block.
fn fulfils(attribute: &Attribute, holder: &Holder) -> bool {
    let last = |path: &str| path.rsplit("::").next().map(str::to_owned);
    let name = last(&attribute.name);
    holder.contract.as_ref().is_some_and(|contract| {
        let mut candidates = contract.candidates.iter();
        last(&contract.written) == name || candidates.any(|one| Some(&one.name) == name.as_ref())
    })
}
