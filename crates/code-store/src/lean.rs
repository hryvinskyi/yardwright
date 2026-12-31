//! Declarations, references, imports and skeletons as JSON without what is known of them from
//! elsewhere.

use std::borrow::Cow;

use rusqlite::Row;
use serde::{Deserialize, Serialize};
use yw_code_model::facts::{
    Attribute, ChildModule, Condition, Declaration, DeclarationKind, Expansion, FileFacts, Import,
    LocalId, NamePath, Parameter, Reference, ReferenceRole, Skeleton, Standing, Supertype, Target,
    Visibility,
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
    #[serde(default, skip_serializing_if = "is_empty")]
    attributes: Cow<'a, [Attribute]>,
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
            attributes,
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
            attributes: attributes.into(),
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
        attributes: lean.attributes.into_owned(),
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

/// What stands where in a file: its declarations, its macros and the modules inside it that other files
/// hold.
#[derive(Serialize, Deserialize)]
struct LeanSkeleton<'a>(
    Vec<LeanStanding<'a>>,
    Vec<LeanExpansion>,
    Cow<'a, [ChildModule]>,
);

/// A declaration without its id: what holds it, its kind, its name, the modules around it, and where its
/// text starts and ends.
#[derive(Serialize, Deserialize)]
struct LeanStanding<'a>(
    Option<LocalId>,
    DeclarationKind,
    Cow<'a, str>,
    Cow<'a, [String]>,
    u32,
    u32,
);

/// A macro: what it stands in, where its name starts and ends, its line and its column.
#[derive(Serialize, Deserialize)]
struct LeanExpansion(Option<LocalId>, u32, u32, u32, u32);

impl<'a> LeanSkeleton<'a> {
    fn of(skeleton: &'a Skeleton) -> Self {
        let Skeleton {
            declarations,
            macros,
            children,
        } = skeleton;
        let standing = |standing: &'a Standing| {
            let Standing {
                id: _,
                container,
                kind,
                name,
                module,
                extent: Span { start, end },
            } = standing;
            LeanStanding(*container, *kind, name.into(), module.into(), *start, *end)
        };
        let expansion = |expansion: &Expansion| {
            let Expansion {
                source,
                site: Site { span, place },
            } = *expansion;
            LeanExpansion(source, span.start, span.end, place.line, place.column)
        };
        Self(
            declarations.iter().map(standing).collect(),
            macros.iter().map(expansion).collect(),
            children.into(),
        )
    }

    fn whole(self) -> Skeleton {
        let Self(declarations, macros, children) = self;
        let standing = |(id, standing)| {
            let LeanStanding(container, kind, name, module, start, end) = standing;
            Standing {
                id: LocalId(id),
                container,
                kind,
                name: name.into_owned(),
                module: module.into_owned(),
                extent: Span { start, end },
            }
        };
        let expansion = |LeanExpansion(source, start, end, line, column)| Expansion {
            source,
            site: Site {
                span: Span { start, end },
                place: Place { line, column },
            },
        };
        Skeleton {
            declarations: (0..).zip(declarations).map(standing).collect(),
            macros: macros.into_iter().map(expansion).collect(),
            children: children.into_owned(),
        }
    }
}

/// The skeleton of a file with these facts, for a column.
pub(crate) fn squeezed_skeleton(facts: &FileFacts) -> serde_json::Result<Vec<u8>> {
    let skeleton = Skeleton::of(facts);
    serde_json::to_vec(&LeanSkeleton::of(&skeleton)).map(|json| squeezed::squeeze(&json))
}

/// The skeleton in a column.
pub(crate) fn skeleton(row: &Row<'_>, column: usize) -> rusqlite::Result<Skeleton> {
    squeezed::json(row, column).map(LeanSkeleton::whole)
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
