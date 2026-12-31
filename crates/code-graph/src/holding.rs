//! Which fields and constants keep a value of a type.

use std::collections::BTreeSet;

use yw_code_engine::{Engine, EngineError};
use yw_code_model::answer::Address;
use yw_code_model::facts::{DeclarationKind, ReferenceRole};
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};

use crate::error::Result;

/// The most of them that are told.
const MOST: usize = 4;

/// How many uses of the type are asked for at once.
const AT_ONCE: usize = 1000;

/// A field or a constant.
struct Holder {
    address: Address,
    is_for_tests: bool,
}

/// The fields and constants whose stated type names the type of a contract, or the one that a method of
/// it belongs to: those for tests last, and how many more there are. None when there is none.
pub(crate) fn tell<R: GraphReader>(
    engine: &Engine<'_, R>,
    reader: &R,
    contract: &Address,
) -> Result<Option<String>> {
    let (path, offset) = (&contract.path, contract.site.span.start);
    let row = reader.declaration_at(path, offset);
    let Some(row) = row.map_err(EngineError::from)? else {
        return Ok(None);
    };
    let holder = row
        .declaration
        .container
        .map(|local| SymbolId { local, ..row.id() });
    let of = match holder {
        Some(id) => reader.declaration(id).map_err(EngineError::from)?,
        None => Some(row),
    };
    let Some(of) = of else {
        return Ok(None);
    };
    let mut holders = Vec::new();
    let is_whole = match gather(engine, reader, of.id(), &mut holders) {
        Ok(is_whole) => is_whole,
        // The answer is there, and what the time did not suffice for is left out of it.
        Err(EngineError::Stopped(_)) => false,
        Err(error) => return Err(error.into()),
    };
    if holders.is_empty() {
        return Ok(None);
    }
    holders.sort_by_key(|holder| holder.is_for_tests);
    let others = holders.len().saturating_sub(MOST);
    let named: Vec<_> = holders.iter().take(MOST).map(Holder::told).collect();
    let mut told = format!(
        "values of type {} are kept in {}",
        of.declaration.name,
        named.join(", ")
    );
    if others > 0 {
        told = format!("{told} and {others} more");
    }
    if !is_whole {
        told.push_str(", and not every place was looked at");
    }
    Ok(Some(told))
}

impl Holder {
    fn told(&self) -> String {
        let Address {
            path,
            qualified,
            site,
            ..
        } = &self.address;
        let place = site.place;
        format!("`{qualified}` ({path}:{}:{})", place.line, place.column)
    }
}

/// Gathers them in the order of their files, and says whether every use of the type was looked at.
fn gather<R: GraphReader>(
    engine: &Engine<'_, R>,
    reader: &R,
    of: SymbolId,
    holders: &mut Vec<Holder>,
) -> std::result::Result<bool, EngineError> {
    let mut seen = BTreeSet::new();
    let mut after = None;
    loop {
        let uses = engine.uses_of(of, after, AT_ONCE)?;
        for one in uses.proven {
            let reference = &one.reference.reference;
            let Some(local) = reference
                .source
                .filter(|_| reference.role == ReferenceRole::Type)
            else {
                continue;
            };
            let id = SymbolId {
                file: one.reference.file.id,
                local,
            };
            if !seen.insert(id) {
                continue;
            }
            let row = reader.declaration(id)?;
            if let Some(row) = row.filter(|row| keeps_a_value(row.declaration.kind)) {
                holders.extend(described(engine, &row)?);
            }
        }
        if uses.stopped.is_some() {
            return Ok(false);
        }
        after = uses.next;
        if after.is_none() {
            return Ok(true);
        }
    }
}

fn described<R: GraphReader>(
    engine: &Engine<'_, R>,
    row: &DeclarationRow,
) -> std::result::Result<Option<Holder>, EngineError> {
    let at = row.declaration.site.span.start;
    let answer = engine.declaration_at(&row.file.path, at)?;
    let node = answer.result.nodes.into_iter().next();
    Ok(node.map(|node| Holder {
        address: node.address,
        is_for_tests: node.test,
    }))
}

const fn keeps_a_value(kind: DeclarationKind) -> bool {
    match kind {
        DeclarationKind::Field | DeclarationKind::Constant => true,
        DeclarationKind::Function
        | DeclarationKind::Method
        | DeclarationKind::Type
        | DeclarationKind::Interface
        | DeclarationKind::Trait
        | DeclarationKind::Enum
        | DeclarationKind::Variant
        | DeclarationKind::Alias
        | DeclarationKind::Module
        | DeclarationKind::Implementation
        | DeclarationKind::Other => false,
    }
}
