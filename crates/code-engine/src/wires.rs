//! How a document of one repository leads to the code of another: both describe one operation, and
//! one side serves what the other uses. A document says what should be there and not what is called,
//! so that nothing here is more than possible.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::answer::{Address, Consumer, Link, LinkParts, Node};
use yw_code_model::digest::{Digest, digest_of_rows};
use yw_code_model::evidence::{Confidence, Evidence, InterfaceDocument, Relation};
use yw_code_model::facts::{DeclarationKind, FileModule};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::interfaces::{InterfaceFact, Protocol, Side};
use yw_code_model::reader::{DeclarationRow, GraphReader};

use crate::delta::Delta;
use crate::error::EngineError;
use crate::lookups::go_on;
use crate::packages::package_of;
use crate::telling::{Piece, Telling, Told};
use crate::view::{Joint, View};
use crate::views::{HOME, Sight, Views};

/// What makes two descriptions those of one operation.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Operation {
    protocol: Protocol,
    /// The method of a request, or the name of an event.
    what: String,
    /// The route of a request without the names of its parameters, or the channel of an event.
    route: String,
    /// Whether an event is sent; none where the two sides describe one operation alike.
    is_sent: Option<bool>,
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

/// An operation as a document of one of the repositories describes it.
type Description<'v, 'r, R> = (&'v View<'r, R>, InterfaceFact);

/// The descriptions of each operation.
type Descriptions<'v, 'r, R> = BTreeMap<Operation, Vec<Description<'v, 'r, R>>>;

/// Everything that the documents of some repositories describe.
fn described<'v, 'r, R: GraphReader + ?Sized>(
    views: impl Iterator<Item = &'v View<'r, R>>,
) -> Result<Descriptions<'v, 'r, R>, EngineError> {
    let mut all: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for view in views {
        for fact in view.engine.question().lookups.interfaces()?.iter() {
            if let Some(operation) = Operation::of(fact) {
                all.entry(operation).or_default().push((view, fact.clone()));
            }
        }
    }
    Ok(all)
}

/// What the documents of the repositories describe that the question is not asked of.
fn described_elsewhere<'s, R: GraphReader + ?Sized>(
    sight: Sight<'s, R>,
) -> Result<Descriptions<'s, 's, R>, EngineError> {
    described(sight.views().all().filter(|view| view.member != HOME))
}

/// Every operation that one of the repositories serves and another one uses.
pub(crate) fn wires_between<R: GraphReader + ?Sized>(
    views: &[&View<'_, R>],
) -> Result<Vec<Wire>, EngineError> {
    let mut wires = Vec::new();
    for described in described(views.iter().copied())?.into_values() {
        let is_shared = described.iter().any(|(view, _)| {
            described
                .iter()
                .any(|(other, _)| view.member != other.member)
        });
        if !is_shared {
            continue;
        }
        let mut servers = Vec::new();
        for (view, fact) in described
            .iter()
            .filter(|(_, fact)| fact.side == Side::Provides)
        {
            if let Some(row) = view.handler_of(fact)? {
                servers.push((*view, fact, Arc::new(row)));
            }
        }
        for (user, fact) in &described {
            wires.extend(wires_of(user, fact, &servers)?);
        }
    }
    Ok(wires)
}

/// The wires from a description of an operation to the code that serves it elsewhere.
fn wires_of<R: GraphReader + ?Sized>(
    user: &View<'_, R>,
    fact: &InterfaceFact,
    servers: &[(&View<'_, R>, &InterfaceFact, Arc<DeclarationRow>)],
) -> Result<Vec<Wire>, EngineError> {
    let servers = servers
        .iter()
        .filter(|(view, ..)| view.member != user.member);
    let ends: Vec<_> = servers.collect();
    if ends.is_empty() {
        return Ok(Vec::new());
    }
    let code = user.handler_of(fact)?.map(Arc::new);
    let open = match (fact.side, fact.protocol, &code) {
        // Whoever sends an event does not receive it by that, and an operation without its code
        // links nothing.
        (Side::Provides, Protocol::Events, _) | (Side::Provides, Protocol::Http, None) => {
            return Ok(Vec::new());
        }
        (Side::Provides, Protocol::Http, Some(_)) => Some((
            GapReason::NotStated,
            "the documents do not say which of the two serves it",
        )),
        (Side::Uses | Side::Unstated, Protocol::Http | Protocol::Events, None) => {
            Some((GapReason::UnresolvedName, "which code uses it is not known"))
        }
        (Side::Uses | Side::Unstated, Protocol::Http | Protocol::Events, Some(_)) => None,
    };
    let mut gaps: Vec<_> = open
        .map(|(reason, what)| unknown(user, fact, reason, what))
        .into_iter()
        .collect();
    let places: BTreeSet<_> = ends
        .iter()
        .map(|(view, _, row)| (view.member, row.id()))
        .collect();
    if places.len() > 1 {
        gaps.push(user.signed(Gap {
            detail: Some(name_of(fact)),
            ..at_the_document(fact, GapReason::SeveralTargets)
        }));
    }
    let node = match &code {
        Some(row) => user.node(row),
        None => user.described(fact)?,
    };
    let wires = ends.into_iter().map(|(view, served, row)| Wire {
        provider: (view.member, Arc::clone(row)),
        user: user.member,
        code: code.clone(),
        node: node.clone(),
        fact: fact.clone(),
        evidence: Evidence::Interface {
            provided: view.document_of(served),
            used: user.document_of(fact),
        },
        gaps: gaps.clone(),
    });
    Ok(wires.collect())
}

fn at_the_document(fact: &InterfaceFact, reason: GapReason) -> Gap {
    Gap {
        path: Some(fact.document.clone()),
        site: Some(fact.site),
        ..Gap::new(reason)
    }
}

/// What is not known of an operation, at the place where the document describes it.
fn unknown<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    fact: &InterfaceFact,
    reason: GapReason,
    what: &str,
) -> Gap {
    view.signed(Gap {
        detail: Some(format!("{}: {what}", name_of(fact))),
        ..at_the_document(fact, reason)
    })
}

/// The operations that have the name of a definition and of which it is not known whether it serves
/// them: another definition may have the same name.
pub(crate) fn unserved<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    row: &DeclarationRow,
) -> Result<Vec<Gap>, EngineError> {
    let all = view.engine.question().lookups.interfaces()?;
    let open = all.iter().filter(|fact| {
        fact.protocol == Protocol::Http
            && fact.side != Side::Uses
            && fact.handler.is_none()
            && fact.operation == row.declaration.name
    });
    let what = "which code serves it is not known";
    Ok(open
        .map(|fact| unknown(view, fact, GapReason::UnresolvedName, what))
        .collect())
}

/// Tells where the documents of other repositories describe an operation that changed. What was
/// changed or removed is used as it was before, and what is new as it is now.
pub(crate) fn tell<R: GraphReader + ?Sized>(
    (before, after): (Sight<'_, R>, Sight<'_, R>),
    delta: &Delta,
    telling: &mut Telling<'_>,
) -> Result<(), EngineError> {
    if !delta.interfaces.is_empty() {
        for view in after.views().all().filter(|view| view.member != HOME) {
            // What uses the operation may be among what was not read there.
            let unread = view.engine.question().lookups.unread_documents()?;
            for gap in unread.values().flatten() {
                telling.tell(Piece::gaps(vec![view.signed(gap.clone())]))?;
            }
        }
        let known = (described_elsewhere(before)?, described_elsewhere(after)?);
        for change in &delta.interfaces {
            let (sight, known, fact) = match (&change.before, &change.after) {
                (Some(fact), _) => (before, &known.0, fact),
                (None, Some(fact)) => (after, &known.1, fact),
                (None, None) => continue,
            };
            let operation = Operation::of(fact);
            let described = operation.and_then(|operation| known.get(&operation));
            for (user, used) in described.into_iter().flatten() {
                go_on(sight.view.engine.budget())?;
                let broken = change.after.is_none() && change.is_certain;
                if let Some(piece) = piece_of((sight.view, fact), (user, used), broken)? {
                    telling.tell(piece)?;
                }
            }
        }
    }
    telling.finish();
    Ok(())
}

/// The possible use of an operation of one document by another; none when the two sides exclude it.
fn piece_of<R: GraphReader + ?Sized>(
    (home, fact): (&View<'_, R>, &InterfaceFact),
    (user, used): (&View<'_, R>, &InterfaceFact),
    broken: bool,
) -> Result<Option<Piece>, EngineError> {
    let is_open = match (fact.protocol, fact.side, used.side) {
        (Protocol::Http | Protocol::Events, Side::Provides, Side::Uses)
        | (Protocol::Http, Side::Provides | Side::Unstated, Side::Unstated)
        | (Protocol::Http, Side::Unstated, Side::Uses) => false,
        (Protocol::Http, Side::Provides, Side::Provides) => true,
        (Protocol::Http | Protocol::Events, Side::Uses, _)
        | (Protocol::Http, Side::Unstated, Side::Provides)
        | (Protocol::Events, Side::Unstated, _)
        | (Protocol::Events, Side::Provides, Side::Provides | Side::Unstated) => return Ok(None),
    };
    let code = user.handler_of(used)?;
    let from = match &code {
        Some(row) => user.node(row),
        None => user.described(used)?,
    };
    let to = home.described(fact)?;
    let mut gaps = Vec::new();
    if is_open || fact.side == Side::Unstated {
        let what = "the documents do not say which of the two serves it";
        gaps.push(unknown(user, used, GapReason::NotStated, what));
    }
    if code.is_none() {
        let what = "which code uses it is not known";
        gaps.push(unknown(user, used, GapReason::UnresolvedName, what));
    }
    let link = Link::new(LinkParts {
        from: from.key.clone(),
        to: to.key.clone(),
        relation: Relation::References,
        confidence: Confidence::Possible,
        at: used.site,
        path: used.document.clone(),
        evidence: vec![Evidence::Interface {
            provided: home.document_of(fact),
            used: user.document_of(used),
        }],
        distance: 1,
    });
    Ok(Some(Piece {
        what: Told::Link(Box::new(Consumer {
            side: home.side,
            broken,
            link,
        })),
        nodes: vec![from, to],
        gaps,
    }))
}

impl Operation {
    /// The operation that is described, whichever side a document takes; none when the document
    /// leaves out what would tell it from others.
    fn of(fact: &InterfaceFact) -> Option<Self> {
        let is_told = match fact.protocol {
            Protocol::Http => fact.method.is_some() && fact.route.is_some(),
            Protocol::Events => fact.route.is_some(),
        };
        is_told.then(|| Self {
            is_sent: None,
            ..Self::in_document(fact)
        })
    }

    /// What tells an operation from the others of its document. One document may both send and
    /// receive an event.
    pub fn in_document(fact: &InterfaceFact) -> Self {
        let route = fact.route.as_deref().unwrap_or_default();
        let (what, route, is_sent) = match fact.protocol {
            Protocol::Http => {
                let what = fact.method.as_ref().unwrap_or(&fact.operation);
                (what.to_ascii_uppercase(), without_names(route), None)
            }
            Protocol::Events => {
                let is_sent = fact.side == Side::Provides;
                (fact.operation.clone(), route.to_owned(), Some(is_sent))
            }
        };
        Self {
            protocol: fact.protocol,
            what,
            route,
            is_sent,
        }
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
pub(crate) fn name_of(fact: &InterfaceFact) -> String {
    let route = fact.route.as_deref().unwrap_or_default();
    let what = match fact.protocol {
        Protocol::Http => fact.method.as_deref().unwrap_or_default(),
        Protocol::Events => &fact.operation,
    };
    format!("{what} {route}")
}

impl<R: GraphReader + ?Sized> View<'_, R> {
    /// The definition that a document leads to by the name of a handler. What serves others is
    /// public.
    fn handler_of(&self, fact: &InterfaceFact) -> Result<Option<DeclarationRow>, EngineError> {
        match &fact.handler {
            Some(name) => self
                .engine
                .definition_named(name, fact.side == Side::Provides),
            None => Ok(None),
        }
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
