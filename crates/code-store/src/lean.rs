//! Declarations and references as JSON without what other columns of their rows hold.
//!
//! There are more of these rows than of all others together, so what they say twice is most of what a
//! store holds.

use std::borrow::Cow;

use rusqlite::Row;
use serde::{Deserialize, Serialize};
use yw_code_model::facts::{
    Condition, Declaration, DeclarationKind, LocalId, NamePath, Parameter, Reference,
    ReferenceRole, Supertype, Target, Visibility,
};
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::terms::Term;

use crate::codec::{digest, json};

/// A declaration without its id, container, name and place in the bytes, and without its digests.
#[derive(Serialize, Deserialize)]
pub(crate) struct LeanDeclaration<'a> {
    #[serde(default, skip_serializing_if = "is_empty")]
    module: Cow<'a, [String]>,
    #[serde(default, skip_serializing_if = "is_empty")]
    generics: Cow<'a, [String]>,
    kind: DeclarationKind,
    visibility: Visibility,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    test: bool,
    /// Whether it is not replaceable, so that what is left out is what most of them are.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    fixed: bool,
    #[serde(default, skip_serializing_if = "is_empty")]
    conditions: Cow<'a, [Condition]>,
    place: Place,
    extent: Span,
    tokens: u32,
    result: Cow<'a, Term>,
    #[serde(default, skip_serializing_if = "is_empty")]
    parameters: Cow<'a, [Parameter]>,
    #[serde(default, skip_serializing_if = "is_empty")]
    supertypes: Cow<'a, [Supertype]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target: Option<Cow<'a, NamePath>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    contract: Option<Cow<'a, NamePath>>,
}

fn is_empty<T>(all: &[T]) -> bool {
    all.is_empty()
}

impl<'a> LeanDeclaration<'a> {
    pub(crate) fn of(declaration: &'a Declaration) -> Self {
        // Every field is named, so that a new one is either kept here or has a column.
        let Declaration {
            id: _,
            container: _,
            module,
            name: _,
            generics,
            kind,
            visibility,
            test,
            replaceable,
            conditions,
            site: Site { span: _, place },
            extent,
            signature: _,
            body: _,
            tokens,
            result,
            parameters,
            supertypes,
            target,
            contract,
        } = declaration;
        Self {
            module: module.into(),
            generics: generics.into(),
            kind: *kind,
            visibility: *visibility,
            test: *test,
            fixed: !replaceable,
            conditions: conditions.into(),
            place: *place,
            extent: *extent,
            tokens: *tokens,
            result: Cow::Borrowed(result),
            parameters: parameters.into(),
            supertypes: supertypes.into(),
            target: target.as_ref().map(Cow::Borrowed),
            contract: contract.as_ref().map(Cow::Borrowed),
        }
    }
}

/// The declaration whose columns begin at `first`: `local`, `container`, `name`, `start`, `end`,
/// `signature`, `body` and `declaration`.
pub(crate) fn declaration(row: &Row<'_>, first: usize) -> rusqlite::Result<Declaration> {
    let lean: LeanDeclaration<'_> = json(row, first + 7)?;
    Ok(Declaration {
        id: LocalId(row.get(first)?),
        container: row.get::<_, Option<u32>>(first + 1)?.map(LocalId),
        module: lean.module.into_owned(),
        name: row.get(first + 2)?,
        generics: lean.generics.into_owned(),
        kind: lean.kind,
        visibility: lean.visibility,
        test: lean.test,
        replaceable: !lean.fixed,
        conditions: lean.conditions.into_owned(),
        site: site(row, first + 3, lean.place)?,
        extent: lean.extent,
        signature: digest(row, first + 5)?,
        body: digest(row, first + 6)?,
        tokens: lean.tokens,
        result: lean.result.into_owned(),
        parameters: lean.parameters.into_owned(),
        supertypes: lean.supertypes.into_owned(),
        target: lean.target.map(Cow::into_owned),
        contract: lean.contract.map(Cow::into_owned),
    })
}

/// The role of a reference, where it leads, its conditions, its line and its column. It is written as
/// a list, for there are more references than anything else.
#[derive(Serialize, Deserialize)]
pub(crate) struct LeanReference<'a>(
    ReferenceRole,
    Cow<'a, Target>,
    Cow<'a, [Condition]>,
    u32,
    u32,
);

impl<'a> LeanReference<'a> {
    pub(crate) fn of(reference: &'a Reference) -> Self {
        let Reference {
            id: _,
            source: _,
            name: _,
            role,
            target,
            conditions,
            site: Site { span: _, place },
        } = reference;
        let Place { line, column } = *place;
        Self(
            *role,
            Cow::Borrowed(target),
            conditions.into(),
            line,
            column,
        )
    }
}

/// The reference whose columns begin at `first`: `local`, `source`, `name`, `start`, `end` and
/// `reference`.
pub(crate) fn reference(row: &Row<'_>, first: usize) -> rusqlite::Result<Reference> {
    let LeanReference(role, target, conditions, line, column) = json(row, first + 5)?;
    Ok(Reference {
        id: LocalId(row.get(first)?),
        source: row.get::<_, Option<u32>>(first + 1)?.map(LocalId),
        name: row.get(first + 2)?,
        role,
        target: target.into_owned(),
        conditions: conditions.into_owned(),
        site: site(row, first + 3, Place { line, column })?,
    })
}

fn site(row: &Row<'_>, first: usize, place: Place) -> rusqlite::Result<Site> {
    Ok(Site {
        span: Span {
            start: row.get(first)?,
            end: row.get(first + 1)?,
        },
        place,
    })
}
