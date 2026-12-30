//! Declarations, references and imports as JSON without what is known of them from elsewhere.

use std::borrow::Cow;

use rusqlite::Row;
use serde::{Deserialize, Serialize};
use yw_code_model::facts::{
    Condition, Declaration, DeclarationKind, Import, LocalId, NamePath, Parameter, Reference,
    ReferenceRole, Supertype, Target, Visibility,
};
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::terms::Term;

use crate::codec::digest;
use crate::squeezed;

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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    rebound: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    on_type: bool,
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
            rebound,
            on_type,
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
            rebound: *rebound,
            on_type: *on_type,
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
    let lean: LeanDeclaration<'_> = squeezed::json(row, first + 7)?;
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
        rebound: lean.rebound,
        on_type: lean.on_type,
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

/// A reference without its id: its source, its name, where its bytes start and end, its role, where it
/// leads, its conditions, its line and its column. It is written as a list, for there are more
/// references than anything else.
#[derive(Serialize, Deserialize)]
pub(crate) struct LeanReference<'a>(
    Option<LocalId>,
    Cow<'a, str>,
    u32,
    u32,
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
            source,
            name,
            role,
            target,
            conditions,
            site,
        } = reference;
        let Site { span, place } = *site;
        let (Span { start, end }, Place { line, column }) = (span, place);
        Self(
            *source,
            name.into(),
            start,
            end,
            *role,
            Cow::Borrowed(target),
            conditions.into(),
            line,
            column,
        )
    }

    /// The reference that has this id.
    pub(crate) fn with(self, id: LocalId) -> Reference {
        let Self(source, name, start, end, role, target, conditions, line, column) = self;
        Reference {
            id,
            source,
            name: name.into_owned(),
            role,
            target: target.into_owned(),
            conditions: conditions.into_owned(),
            site: Site {
                span: Span { start, end },
                place: Place { line, column },
            },
        }
    }
}

/// An import: its name, whether others can take it on, what it takes in, whether that is everything of a
/// module, its conditions, where its bytes start and end, its line and its column. It is written as a
/// list, for a file has all its imports read at once.
#[derive(Serialize, Deserialize)]
pub(crate) struct LeanImport<'a>(
    Option<Cow<'a, str>>,
    bool,
    Cow<'a, NamePath>,
    bool,
    Cow<'a, [Condition]>,
    u32,
    u32,
    u32,
    u32,
);

impl<'a> LeanImport<'a> {
    pub(crate) fn of(import: &'a Import) -> Self {
        let Import {
            name,
            exported,
            path,
            everything,
            conditions,
            site,
        } = import;
        let Site { span, place } = *site;
        let (Span { start, end }, Place { line, column }) = (span, place);
        Self(
            name.as_deref().map(Cow::Borrowed),
            *exported,
            Cow::Borrowed(path),
            *everything,
            conditions.into(),
            start,
            end,
            line,
            column,
        )
    }

    fn whole(self) -> Import {
        let Self(name, exported, path, everything, conditions, start, end, line, column) = self;
        Import {
            name: name.map(Cow::into_owned),
            exported,
            path: path.into_owned(),
            everything,
            conditions: conditions.into_owned(),
            site: Site {
                span: Span { start, end },
                place: Place { line, column },
            },
        }
    }
}

/// The import in a column.
pub(crate) fn import(row: &Row<'_>, column: usize) -> rusqlite::Result<Import> {
    squeezed::json(row, column).map(LeanImport::whole)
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
