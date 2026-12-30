//! The operations that the documents of a view describe, and the code that they lead to.

#[cfg(test)]
#[path = "documents_tests.rs"]
mod tests;

use serde::{Deserialize, Serialize};
use yw_code_engine::{Engine, EngineError};
use yw_code_languages::{Described, InterfaceReport};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::interfaces::{InterfaceFact, Protocol, Side};
use yw_code_model::names::RelativePath;
use yw_code_model::reader::GraphReader;

use crate::asking::Unlimited;

/// The most that is kept of the operations of all documents, in bytes of JSON.
pub(crate) const MOST_BYTES: usize = 8 * 1024 * 1024;

/// What a document says, as it is kept.
#[derive(Serialize)]
struct ToKeep<'a> {
    operations: Vec<(Option<&'a str>, &'a InterfaceFact)>,
    gaps: &'a [Gap],
    has_more: bool,
}

#[derive(Deserialize)]
struct Kept {
    operations: Vec<(Option<String>, InterfaceFact)>,
    gaps: Vec<Gap>,
    has_more: bool,
}

/// What a document says, as a text; none when it cannot be written, so that it is read anew each time.
pub(crate) fn to_keep(report: &InterfaceReport) -> Option<String> {
    let InterfaceReport {
        operations,
        gaps,
        has_more,
    } = report;
    let operations = operations.iter();
    let kept = ToKeep {
        operations: operations
            .map(|Described { name, fact }| (name.as_deref(), fact))
            .collect(),
        gaps,
        has_more: *has_more,
    };
    serde_json::to_string(&kept).ok()
}

/// What such a text says; none when it is not one.
pub(crate) fn from_kept(text: &str) -> Option<InterfaceReport> {
    let Kept {
        operations,
        gaps,
        has_more,
    } = serde_json::from_str(text).ok()?;
    let operations = operations.into_iter();
    Some(InterfaceReport {
        operations: operations
            .map(|(name, fact)| Described { name, fact })
            .collect(),
        gaps,
        has_more,
    })
}

/// What the documents of a view say. Nothing in it rests on the code.
#[derive(Debug, Default)]
pub(crate) struct Documents {
    operations: Vec<Described>,
    /// What is not known of them.
    pub(crate) gaps: Vec<Gap>,
    /// How long the operations are.
    size: usize,
}

impl Documents {
    /// Takes in what one document says. When the operations of all together would be longer than
    /// `most`, those of the document are left out.
    pub(crate) fn take(&mut self, document: &RelativePath, report: InterfaceReport, most: usize) {
        let InterfaceReport {
            operations,
            gaps,
            has_more,
        } = report;
        self.gaps.extend(gaps);
        let lengths = operations.iter().map(|one| {
            // What cannot be written could not be kept either.
            serde_json::to_vec(&one.fact).map_or(usize::MAX, |text| text.len())
        });
        let size = lengths.fold(self.size, usize::saturating_add);
        let is_kept = operations.is_empty() || size <= most;
        if is_kept {
            self.size = size;
            self.operations.extend(operations);
        } else {
            let count = operations.len();
            self.gaps.push(Gap {
                path: Some(document.clone()),
                detail: Some(format!(
                    "the documents together describe too much, and {count} operations of this one \
                     are not kept"
                )),
                ..Gap::new(GapReason::TooManyFacts)
            });
        }
        if has_more || !is_kept {
            self.leave(document, None);
        }
    }

    /// Says that a document may describe operations which are not among these, and why that is when no
    /// other gap of the document tells it.
    pub(crate) fn leave(&mut self, document: &RelativePath, why: Option<&str>) {
        self.gaps.push(Gap {
            path: Some(document.clone()),
            detail: why.map(str::to_owned),
            ..Gap::new(GapReason::OperationsUnread)
        });
    }

    /// The operations with the code that has their names. A document says of an operation of HTTP
    /// only what it is like, so that a repository serves it when exactly one public definition has
    /// its name.
    pub(crate) fn over<R: GraphReader>(
        &self,
        reader: &R,
    ) -> Result<Vec<InterfaceFact>, EngineError> {
        let engine = Engine::new(reader, &Unlimited);
        let operations = self.operations.iter();
        operations
            .map(|Described { name, fact }| {
                let is_offered = match (fact.protocol, fact.side) {
                    (Protocol::Http, _) | (Protocol::Events, Side::Provides) => true,
                    (Protocol::Events, Side::Uses | Side::Unstated) => false,
                };
                let handler = match name {
                    Some(name) if engine.definition_named(name, is_offered)?.is_some() => {
                        Some(name.clone())
                    }
                    Some(_) | None => None,
                };
                let side = match fact.protocol {
                    Protocol::Http if handler.is_some() => Side::Provides,
                    Protocol::Http | Protocol::Events => fact.side,
                };
                Ok(InterfaceFact {
                    side,
                    handler,
                    ..fact.clone()
                })
            })
            .collect()
    }
}
