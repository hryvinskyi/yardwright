//! The functions that are cited, in one view.

use std::collections::BTreeMap;

use serde::Serialize;
use yw_code_languages::Languages;
use yw_code_model::digest::{Digest, Digester};
use yw_code_model::facts::{Declaration, DeclarationKind, FileFacts, LocalId};
use yw_code_model::names::RelativePath;

use super::citations::{Citations, Part};
use crate::asking::Unlimited;
use crate::error::Result;
use crate::extractor::unread_part;
use crate::selection::Left;
use crate::source::Files;

/// What stands in one view for a citation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Evidence {
    /// The function.
    Matched {
        /// The line in which it begins, from 1.
        line: u32,
        /// The byte of that line, from 1.
        column: u32,
        /// The byte of the file at which it begins, from 0.
        start: u32,
        /// The byte behind it.
        end: u32,
        /// The digest of what the cited part says.
        sha256: Digest,
    },
    /// It is not there.
    Missing {
        /// Why.
        reason: &'static str,
    },
    /// It is not known whether it is there, or which one it is.
    Uncertain {
        /// Why.
        reason: &'static str,
    },
}

/// What stands for each citation, in their order.
pub(super) fn evidence(
    files: &Files<'_>,
    languages: &Languages,
    citations: &Citations<'_>,
) -> Result<Vec<Evidence>> {
    let mut found = vec![
        Evidence::Missing {
            reason: "symbol_not_found",
        };
        citations.count
    ];
    let mut tell = |at: usize, evidence: Evidence| {
        if let Some(place) = found.get_mut(at) {
            *place = evidence;
        }
    };
    for (path, names) in &citations.by_file {
        let facts = match read(files, languages, path)? {
            Ok(facts) => facts,
            Err(why) => {
                for (at, _) in names.values().flatten() {
                    tell(*at, why.clone());
                }
                continue;
            }
        };
        for (name, functions) in functions(&facts, names) {
            for (at, part) in names.get(name.as_str()).into_iter().flatten() {
                let evidence = match functions.as_slice() {
                    [one] => part_of(one, *part, &facts),
                    _ => Evidence::Uncertain {
                        reason: "ambiguous_declaration",
                    },
                };
                tell(*at, evidence);
            }
        }
    }
    Ok(found)
}

/// The facts of a file, or why there are none that a verdict can rest on.
fn read(
    files: &Files<'_>,
    languages: &Languages,
    path: &RelativePath,
) -> Result<std::result::Result<FileFacts, Evidence>> {
    let uncertain = |reason| Ok(Err(Evidence::Uncertain { reason }));
    let selection = files.selection();
    match selection.left.get(path) {
        Some(Left::Excluded(_)) => return uncertain("excluded_file"),
        Some(Left::TooLarge(_)) => return uncertain("too_large"),
        Some(Left::Closed) => return uncertain("closed_file"),
        Some(Left::WithoutCode) => return uncertain("unsupported_language"),
        None => {}
    }
    let Some(adapter) = languages.of(path) else {
        return uncertain("unsupported_language");
    };
    if selection.closed_around(path).is_some() {
        return uncertain("closed_file");
    }
    if !selection.files.contains_key(path) {
        return Ok(Err(Evidence::Missing {
            reason: "file_not_in_view",
        }));
    }
    let facts = adapter.extract(path, &files.text(path)?, &Unlimited)?;
    // Behind what was not read a second function of the same name could stand.
    if let Some(reason) = unread_part(&facts) {
        return uncertain(reason);
    }
    Ok(Ok(facts))
}

/// The functions of a file that are cited, by the names that citations use.
fn functions<'f, V>(
    facts: &'f FileFacts,
    names: &BTreeMap<&str, V>,
) -> BTreeMap<String, Vec<&'f Declaration>> {
    let mut found: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for one in &facts.declarations {
        if !is_function(one.kind) {
            continue;
        }
        let name = match holder(facts, one.container) {
            Some(holder) => format!("{}::{}", holder.name, one.name),
            None => one.name.clone(),
        };
        if names.contains_key(name.as_str()) {
            found.entry(name).or_default().push(one);
        }
    }
    found
}

/// The type that holds a declaration, whatever functions stand between the two.
fn holder(facts: &FileFacts, mut container: Option<LocalId>) -> Option<&Declaration> {
    loop {
        let above = facts
            .declarations
            .get(usize::try_from(container?.0).ok()?)?;
        if !is_function(above.kind) {
            return Some(above);
        }
        container = above.container;
    }
}

const fn is_function(kind: DeclarationKind) -> bool {
    match kind {
        DeclarationKind::Function | DeclarationKind::Method => true,
        DeclarationKind::Field
        | DeclarationKind::Constant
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

fn part_of(function: &Declaration, part: Part, facts: &FileFacts) -> Evidence {
    let sha256 = match part {
        Part::Signature => function.signature,
        Part::Definition if function.tokens == 0 => {
            return Evidence::Uncertain {
                reason: "no_implementation",
            };
        }
        Part::Definition => {
            let mut digester = Digester::new();
            digester.part(function.signature.as_bytes());
            digester.part(function.body.as_bytes());
            digester.finish()
        }
    };
    let extent = function.extent;
    match facts.lines.place(extent.start) {
        Some(place) => Evidence::Matched {
            line: place.line,
            column: place.column,
            start: extent.start,
            end: extent.end,
            sha256,
        },
        None => Evidence::Uncertain {
            reason: "syntax_error",
        },
    }
}
