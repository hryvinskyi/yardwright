//! Every item of the caller's project as one file: `GET /v1/project/items.csv`, a table, and `GET
//! /v1/project/items.json`, a document with all that is shown of each item. The file is sent while it is
//! read, part by part, so it is not the project at one moment; its name tells when the reading began.

use std::borrow::Cow;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use yw_app::use_cases::{ExportedItem, ItemsExport, ItemsPart};
use yw_domain::ids::ItemId;
use yw_domain::item::Severity;
use yw_domain::project::{ProjectName, ProjectSlug};

use crate::auth::Authed;
use crate::csv::{self, Cell};
use crate::error::ApiError;
use crate::http::AppState;
use crate::pieces::{Piece, body_of};
use crate::views::items::ItemAnswer;

/// The table.
///
/// # Errors
/// `forbidden` for an integration, and `too_many_downloads` when no turn came.
pub async fn table(State(state): State<AppState>, actor: Authed) -> Result<Response, ApiError> {
    file::<Table>(state, actor).await
}

/// The document.
///
/// # Errors
/// As [`table`].
pub async fn document(State(state): State<AppState>, actor: Authed) -> Result<Response, ApiError> {
    file::<Document>(state, actor).await
}

/// How the items become one file.
trait ItemsFile: 'static {
    /// What the name of the file ends with.
    const EXTENSION: &'static str;
    const MEDIA_TYPE: &'static str;
    /// How many bytes of an item's notes the file has at most.
    const NOTES_BUDGET: usize;
    /// What stands after the last item.
    const END: &'static str;

    /// What stands before the first item.
    fn start(export: &ItemsExport) -> Result<String, ApiError>;

    /// One item; `is_first` in the whole file.
    fn item(item: ExportedItem, is_first: bool) -> Result<String, ApiError>;
}

/// The answer that carries the file. Its first part is read before the answer starts, so a refusal is an
/// ordinary one.
async fn file<F: ItemsFile>(state: AppState, Authed(actor): Authed) -> Result<Response, ApiError> {
    let export = state.app.export_items.begin(&actor).await?;
    let turn = state.files.downloads.take(&actor).await;
    let place = turn.ok_or_else(ApiError::too_many_downloads)?;
    let part = state.app.export_items.next(&actor, None, F::NOTES_BUDGET);
    let first = piece::<F>(F::start(&export)?, part.await?, true)?;

    let patience = state.files.timeout;
    let body = body_of(first, patience, move |after: ItemId| {
        let _held = &place;
        let (app, actor) = (state.app.clone(), actor.clone());
        async move {
            let part = app.export_items.next(&actor, Some(after), F::NOTES_BUDGET);
            let read = part.await.map_err(ApiError::from);
            let made = read.and_then(|part| piece::<F>(String::new(), part, false));
            made.inspect_err(|_| tracing::warn!("a file of the items was broken off"))
                .ok()
        }
    });
    let headers = [
        (
            header::CONTENT_TYPE,
            HeaderValue::from_static(F::MEDIA_TYPE),
        ),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
        (header::CONTENT_DISPOSITION, saved_as(&export, F::EXTENSION)),
    ];
    Ok((headers, body).into_response())
}

/// The part as a piece of the file, `before` in front of it.
fn piece<F: ItemsFile>(
    before: String,
    part: ItemsPart,
    is_first: bool,
) -> Result<Piece<ItemId>, ApiError> {
    let mut text = before;
    for (n, item) in part.items.into_iter().enumerate() {
        text.push_str(&F::item(item, is_first && n == 0)?);
    }
    if part.next.is_none() {
        text.push_str(F::END);
    }
    Ok(Piece {
        bytes: Bytes::from(text),
        next: part.next,
    })
}

/// The name the file is saved under: the project, and when its reading began.
fn saved_as(export: &ItemsExport, extension: &str) -> HeaderValue {
    let at = to_the_second(export.started_at).replace(['-', ':'], "");
    let name = format!("{}-items-{at}.{extension}", export.slug);
    HeaderValue::from_str(&format!("attachment; filename=\"{name}\""))
        .unwrap_or_else(|_| HeaderValue::from_static("attachment"))
}

/// The time without its fraction, which a spreadsheet program does not read.
fn to_the_second(at: OffsetDateTime) -> String {
    let whole = at.replace_nanosecond(0).unwrap_or(at);
    whole.format(&Rfc3339).unwrap_or_default()
}

/// A table: a row for each item, with its fields.
struct Table;

/// A column: its name, and its cell in the row of an item.
type Column = (&'static str, for<'a> fn(&'a ExportedItem) -> Cell<'a>);

const COLUMNS: [Column; 18] = [
    ("number", |one| {
        Cell::Value(one.context.state.id.to_string())
    }),
    ("ref", |one| {
        let reference = one.context.state.external_ref.as_ref();
        reference.map_or(Cell::Empty, |name| Cell::Text(Cow::Owned(name.to_string())))
    }),
    ("title", |one| text(Some(one.context.state.title.as_str()))),
    ("summary", |one| {
        text(Some(one.context.state.summary.as_str()))
    }),
    ("status", |one| {
        Cell::Value(one.context.state.status.as_str().to_owned())
    }),
    ("stage", |one| {
        Cell::Value(one.context.state.stage.as_str().to_owned())
    }),
    ("priority", |one| {
        Cell::Value(one.context.state.priority.to_string())
    }),
    ("severity", |one| {
        text(one.context.state.severity.map(Severity::as_str))
    }),
    ("module", |one| {
        text(one.context.state.module.as_ref().map(|name| name.as_str()))
    }),
    ("environment", |one| {
        text(
            one.context
                .state
                .environment
                .as_ref()
                .map(|name| name.as_str()),
        )
    }),
    ("work_type", |one| {
        text(
            one.context
                .state
                .work_type
                .as_ref()
                .map(|name| name.as_str()),
        )
    }),
    ("labels", |one| {
        listed(one.context.state.labels.iter().map(|name| name.as_str()))
    }),
    ("parent", |one| {
        let parent = one.context.state.parent;
        parent.map_or(Cell::Empty, |parent| Cell::Value(parent.to_string()))
    }),
    ("holder", |one| {
        text(one.item.claim.as_ref().map(|claim| claim.holder.as_str()))
    }),
    ("pull_requests", |one| {
        let prs = one.context.computed.pull_requests.iter();
        listed(prs.map(|reported| reported.pr.as_str()))
    }),
    ("created_at", |one| {
        moment(Some(one.context.state.created_at))
    }),
    ("changed_at", |one| moment(one.changed_at)),
    ("completed_at", |one| moment(one.completed_at)),
];

fn text(value: Option<&str>) -> Cell<'_> {
    value.map_or(Cell::Empty, |value| Cell::Text(Cow::Borrowed(value)))
}

fn listed<'a>(values: impl Iterator<Item = &'a str>) -> Cell<'a> {
    let values: Vec<&str> = values.collect();
    Cell::Text(Cow::Owned(values.join(", ")))
}

fn moment(at: Option<OffsetDateTime>) -> Cell<'static> {
    at.map_or(Cell::Empty, |at| Cell::Value(to_the_second(at)))
}

impl ItemsFile for Table {
    const EXTENSION: &'static str = "csv";
    const MEDIA_TYPE: &'static str = "text/csv; charset=utf-8";
    const NOTES_BUDGET: usize = 0;
    const END: &'static str = "";

    fn start(_: &ItemsExport) -> Result<String, ApiError> {
        let names = COLUMNS.map(|(name, _)| Cell::Value(name.to_owned()));
        Ok(format!("{}{}", csv::MARK, csv::row(names)))
    }

    fn item(item: ExportedItem, _: bool) -> Result<String, ApiError> {
        Ok(csv::row(COLUMNS.map(|(_, cell)| cell(&item))))
    }
}

/// A document: each item as it is answered alone, the evidence of its completion cut like there.
struct Document;

/// Whose items a document has.
#[derive(Serialize)]
struct ProjectOf<'a> {
    slug: &'a ProjectSlug,
    /// What an admin called it; `null` when nobody did.
    name: Option<&'a ProjectName>,
}

/// An item of a document.
#[derive(Serialize)]
struct ItemOf {
    #[serde(flatten)]
    answer: ItemAnswer,
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    changed_at: Option<OffsetDateTime>,
    /// When it was completed; `null` unless it is done.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    completed_at: Option<OffsetDateTime>,
}

impl ItemsFile for Document {
    const EXTENSION: &'static str = "json";
    const MEDIA_TYPE: &'static str = "application/json";
    const NOTES_BUDGET: usize = usize::MAX;
    const END: &'static str = "]}";

    fn start(export: &ItemsExport) -> Result<String, ApiError> {
        let project = json(&ProjectOf {
            slug: &export.slug,
            name: export.name.as_ref(),
        })?;
        let started_at = json(&export.started_at.format(&Rfc3339).unwrap_or_default())?;
        Ok(format!(
            r#"{{"project":{project},"started_at":{started_at},"items":["#
        ))
    }

    fn item(item: ExportedItem, is_first: bool) -> Result<String, ApiError> {
        let item = json(&ItemOf {
            answer: ItemAnswer::of(item.item, item.context)?,
            changed_at: item.changed_at,
            completed_at: item.completed_at,
        })?;
        Ok(if is_first { item } else { format!(",{item}") })
    }
}

fn json<T: Serialize>(value: &T) -> Result<String, ApiError> {
    serde_json::to_string(value).map_err(|error| {
        tracing::error!(error = %error, "an item could not be written");
        ApiError::internal()
    })
}
