//! How a document of one repository leads to the code of another: both describe one operation, and
//! one side serves what the other uses. A document says what should be there and not what is called,
//! so that nothing here is more than possible.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::answer::{Address, Node};
use yw_code_model::digest::{Digest, digest_of_rows};
use yw_code_model::evidence::{Confidence, Evidence, InterfaceDocument, Relation};
use yw_code_model::facts::{DeclarationKind, FileModule, Visibility};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::interfaces::{InterfaceFact, Protocol, Side};
use yw_code_model::reader::{DeclarationRow, GraphReader};

use crate::error::EngineError;
use crate::packages::package_of;
use crate::view::{Joint, View};
use crate::views::Views;

/// What makes two descriptions those of one operation.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Operation {
    protocol: Protocol,
    /// The method of a request, or the name of an event.
    what: String,
    /// The route of a request without the names of its parameters, or the channel of an event.
    route: String,
}

/// An operation that code of one repository serves and a document of another one uses.
pub(crate) struct Wire {
    provider: (usize, Arc<DeclarationRow>),
    user: usize,
    /// The code that uses it, where the document leads to it.
    code: Option<Arc<DeclarationRow>>,
    /// That code, or else the operation as the document has it.
    node: Node,
    fact: InterfaceFact,
    evidence: Evidence,
    gaps: Vec<Gap>,
}

impl Wire {
    pub fn is_served_by(&self, member: usize, row: &DeclarationRow) -> bool {
        self.provider.0 == member && self.provider.1.id() == row.id()
    }

    pub fn is_used_by(&self, member: usize, row: &DeclarationRow) -> bool {
        self.user == member && self.code.as_ref().is_some_and(|code| code.id() == row.id())
    }

    /// The link that this is, seen from the use, or from what is used when `comes_from_other`.
    pub fn joint<R: GraphReader + ?Sized>(
        &self,
        views: &Views<'_, R>,
        comes_from_other: bool,
    ) -> Joint {
        let (provider, row) = &self.provider;
        let (other, member) = if comes_from_other {
            (self.code.clone(), self.user)
        } else {
            (Some(Arc::clone(row)), *provider)
        };
        Joint {
            from: self.node.clone(),
            to: views.member(*provider).node(row),
            relation: Relation::References,
            confidence: Confidence::Possible,
            at: self.fact.site,
            path: self.fact.document.clone(),
            evidence: vec![self.evidence.clone()],
            comes_from_other,
            other,
            member,
            gaps: self.gaps.clone(),
            reference: None,
        }
    }
}

/// Every operation that one of the repositories serves and another one uses.
pub(crate) fn wires_between<R: GraphReader + ?Sized>(
    views: &[&View<'_, R>],
) -> Result<Vec<Wire>, EngineError> {
    let mut provided: BTreeMap<Operation, Vec<(&View<'_, R>, InterfaceFact)>> = BTreeMap::new();
    let mut used = Vec::new();
    for view in views {
        for fact in view.engine.question().lookups.interfaces()?.iter() {
            let Some(operation) = Operation::of(fact) else {
                continue;
            };
            match fact.side {
                Side::Provides => {
                    let same = provided.entry(operation).or_default();
                    same.push((*view, fact.clone()));
                }
                Side::Uses | Side::Unstated => used.push((*view, operation, fact.clone())),
            }
        }
    }
    let mut wires = Vec::new();
    for (user, operation, fact) in used {
        let mut ends: Vec<(&View<'_, R>, &InterfaceFact, Arc<DeclarationRow>)> = Vec::new();
        for (view, served) in provided.get(&operation).into_iter().flatten() {
            if view.member != user.member
                && let Some(row) = view.handler_of(served, true)?
            {
                ends.push((*view, served, row));
            }
        }
        if ends.is_empty() {
            continue;
        }
        let code = user.handler_of(&fact, false)?;
        let node = match &code {
            Some(row) => user.node(row),
            None => user.described(&fact)?,
        };
        let servers: BTreeSet<_> = ends
            .iter()
            .map(|(view, _, row)| (view.member, row.id()))
            .collect();
        let choice = (servers.len() > 1).then(|| {
            user.signed(Gap {
                path: Some(fact.document.clone()),
                site: Some(fact.site),
                detail: Some(name_of(&fact)),
                ..Gap::new(GapReason::SeveralTargets)
            })
        });
        for (view, served, row) in ends {
            wires.push(Wire {
                provider: (view.member, row),
                user: user.member,
                code: code.clone(),
                node: node.clone(),
                evidence: Evidence::Interface {
                    provided: view.document_of(served),
                    used: user.document_of(&fact),
                },
                gaps: choice.iter().cloned().collect(),
                fact: fact.clone(),
            });
        }
    }
    Ok(wires)
}

impl Operation {
    /// The operation that is described; none when the document leaves out what would tell it from
    /// others.
    fn of(fact: &InterfaceFact) -> Option<Self> {
        let route = fact.route.as_ref()?;
        Some(match fact.protocol {
            Protocol::Http => Self {
                protocol: fact.protocol,
                what: fact.method.as_ref()?.to_ascii_uppercase(),
                route: without_names(route),
            },
            Protocol::Events => Self {
                protocol: fact.protocol,
                what: fact.operation.clone(),
                route: route.clone(),
            },
        })
    }
}

/// A route in which every parameter stands without its name.
fn without_names(route: &str) -> String {
    let mut plain = String::new();
    let mut is_inside = false;
    for letter in route.chars() {
        is_inside &= letter != '}';
        if !is_inside {
            plain.push(letter);
        }
        is_inside |= letter == '{';
    }
    plain
}

/// An operation as a person reads it.
fn name_of(fact: &InterfaceFact) -> String {
    let route = fact.route.as_deref().unwrap_or_default();
    let what = match fact.protocol {
        Protocol::Http => fact.method.as_deref().unwrap_or_default(),
        Protocol::Events => &fact.operation,
    };
    format!("{what} {route}")
}

impl<R: GraphReader + ?Sized> View<'_, R> {
    /// The only definition that has the name of a handler, tests left out.
    fn handler_of(
        &self,
        fact: &InterfaceFact,
        is_offered: bool,
    ) -> Result<Option<Arc<DeclarationRow>>, EngineError> {
        let Some(name) = &fact.handler else {
            return Ok(None);
        };
        let named = self.engine.question().lookups.named(name, |row| {
            let is_code = match row.declaration.kind {
                DeclarationKind::Module | DeclarationKind::Implementation => false,
                DeclarationKind::Function
                | DeclarationKind::Method
                | DeclarationKind::Field
                | DeclarationKind::Constant
                | DeclarationKind::Type
                | DeclarationKind::Interface
                | DeclarationKind::Trait
                | DeclarationKind::Enum
                | DeclarationKind::Variant
                | DeclarationKind::Alias
                | DeclarationKind::Other => true,
            };
            is_code && (!is_offered || row.declaration.visibility == Visibility::Public)
        })?;
        let mut rows = named.rows;
        rows.retain(|row| !self.node(row).test);
        let is_only = rows.len() == 1 && !named.cut;
        Ok(rows.pop().filter(|_| is_only))
    }

    fn document_of(&self, fact: &InterfaceFact) -> InterfaceDocument {
        InterfaceDocument {
            repository: self.repository().clone(),
            document: fact.document.clone(),
            version: fact.version.clone(),
        }
    }

    /// An operation of a document that leads to no code, as an answer shows it.
    fn described(&self, fact: &InterfaceFact) -> Result<Node, EngineError> {
        let qualified = name_of(fact);
        let file = self.engine.question().lookups.file(&fact.document)?;
        let own = digest_of_rows([fact])?;
        let address = Address {
            repository: self.repository().clone(),
            path: fact.document.clone(),
            module: file.as_ref().map_or_else(
                || FileModule::Tree(Vec::new()),
                |row| row.file.module.clone(),
            ),
            site: fact.site,
            extent: fact.site.span,
            digest: file.map_or(own, |row| row.file.content),
            qualified: qualified.clone(),
        };
        Ok(Node {
            key: address.key(),
            address,
            kind: DeclarationKind::Other,
            test: false,
            conditions: Vec::new(),
            signature: Digest::of(qualified.as_bytes()),
            body: own,
            package: package_of(&self.packages, &fact.document).map(|package| package.name.clone()),
        })
    }
}
