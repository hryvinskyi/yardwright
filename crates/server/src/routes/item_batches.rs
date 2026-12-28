//! `PUT /v1/items`: the items an importer reports in a batch.

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_app::use_cases::UpsertReport;
use yw_domain::ids::ItemId;
use yw_domain::import::{
    EdgeRefused, ImportBatch, ItemChange, Listing, PlannedItem, RefusedEdge, ReportedItem,
};
use yw_domain::item::{ExternalRef, HintDropped, Priority, SourceId, SourceStatus, Title};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{parse, parse_required};
use crate::http::AppState;
use crate::views::reply;

/// The body of `PUT /v1/items`: a batch of an importer.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpsertBody {
    source: Option<String>,
    complete: Option<bool>,
    items: Option<Vec<ReportedBody>>,
}

/// One item of a batch.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportedBody {
    #[serde(rename = "ref")]
    external_ref: Option<String>,
    title: Option<String>,
    closed: Option<bool>,
    blocker: Option<bool>,
    areas_hint: Option<Vec<String>>,
    priority: Option<u8>,
    source_status: Option<String>,
    blocked_by: Option<Vec<String>>,
}

impl ReportedBody {
    /// The item as the domain reads it, each refusal naming the field at fault by its place in the
    /// batch.
    fn reported(self, n: usize) -> Result<ReportedItem, ApiError> {
        let field = |name: &str| format!("items[{n}].{name}");
        let reference = parse_required(
            &field("ref"),
            self.external_ref.as_deref(),
            ExternalRef::parse,
        )?;
        let title = parse_required(&field("title"), self.title.as_deref(), Title::parse)?;
        let listing = if self.blocker.unwrap_or(false) {
            None
        } else {
            Some(Listing {
                areas_hint: self.areas_hint.unwrap_or_default(),
                priority: self
                    .priority
                    .map(|number| {
                        Priority::new(number)
                            .map_err(|reason| ApiError::invalid_field(&field("priority"), &reason))
                    })
                    .transpose()?
                    .unwrap_or_default(),
                source_status: self
                    .source_status
                    .as_deref()
                    .map(|text| parse(&field("source_status"), text, SourceStatus::parse))
                    .transpose()?,
                blocked_by: self
                    .blocked_by
                    .unwrap_or_default()
                    .iter()
                    .enumerate()
                    .map(|(m, text)| {
                        parse(
                            &format!("items[{n}].blocked_by[{m}]"),
                            text,
                            ExternalRef::parse,
                        )
                    })
                    .collect::<Result<_, _>>()?,
            })
        };
        Ok(ReportedItem {
            reference,
            title,
            closed: self.closed.unwrap_or(false),
            listing,
        })
    }
}

#[derive(Serialize)]
struct UpsertAnswer {
    items: Vec<UpsertedView>,
    closed: Vec<ItemId>,
    edges_added: usize,
    edges_removed: usize,
    refused_edges: Vec<RefusedEdgeView>,
}

#[derive(Serialize)]
struct UpsertedView {
    #[serde(rename = "ref")]
    external_ref: ExternalRef,
    /// `created`, `updated`, `unchanged`, `skipped_closed` or `refused`.
    outcome: &'static str,
    id: Option<ItemId>,
    dropped_hints: Vec<DroppedHintView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    refusal: Option<RefusalView>,
}

#[derive(Serialize)]
struct DroppedHintView {
    area: String,
    reason: HintDropped,
}

#[derive(Serialize)]
struct RefusalView {
    code: &'static str,
    message: String,
}

#[derive(Serialize)]
struct RefusedEdgeView {
    item: ExternalRef,
    blocked_by: ExternalRef,
    reason: &'static str,
    message: String,
}

impl UpsertAnswer {
    fn of(report: UpsertReport) -> Self {
        Self {
            items: report.items.into_iter().map(UpsertedView::of).collect(),
            closed: report.closed,
            edges_added: report.edges_added,
            edges_removed: report.edges_removed,
            refused_edges: report
                .refused_edges
                .into_iter()
                .map(RefusedEdgeView::of)
                .collect(),
        }
    }
}

impl UpsertedView {
    fn of(planned: PlannedItem) -> Self {
        let id = planned.change.id();
        let (outcome, refusal) = match planned.change {
            ItemChange::Create { .. } => ("created", None),
            ItemChange::Update { .. } => ("updated", None),
            ItemChange::Unchanged { .. } => ("unchanged", None),
            ItemChange::SkippedClosed => ("skipped_closed", None),
            ItemChange::Refused(refused) => {
                let error = ApiError::from(yw_app::AppError::Create(refused));
                (
                    "refused",
                    Some(RefusalView {
                        code: error.code(),
                        message: error.message().to_owned(),
                    }),
                )
            }
        };
        Self {
            external_ref: planned.reference,
            outcome,
            id,
            dropped_hints: planned
                .dropped_hints
                .into_iter()
                .map(|dropped| DroppedHintView {
                    area: dropped.text,
                    reason: dropped.reason,
                })
                .collect(),
            refusal,
        }
    }
}

impl RefusedEdgeView {
    fn of(edge: RefusedEdge) -> Self {
        Self {
            reason: match edge.reason {
                EdgeRefused::UnknownBlocker => "unknown_blocker",
                EdgeRefused::SelfDependency => "self_dependency",
                EdgeRefused::Cycle => "dependency_cycle",
            },
            message: crate::error::sentence(&edge.reason.to_string()),
            item: edge.item,
            blocked_by: edge.blocked_by,
        }
    }
}

/// Creates and updates the items an importer reports, keyed by reference, and replaces each listed
/// item's imported dependencies: `200` with what happened to each item and each refused edge. A
/// claim is completed and its holder told when the item is one of the batch's source that the
/// batch reports closed, listed or carried as a blocker, or that its complete batch leaves out; a
/// claim gives its areas up and its holder is told when the batch moves its item into a state the
/// settings' `free_areas_at` lists; besides that, a batch equal to what is stored changes nothing. Only an admin and the importer
/// may send one; the role is checked before the body is read.
///
/// # Errors
/// `forbidden` for a member; `invalid_request` naming the field at fault; `batch_too_large`,
/// `invalid_batch` or `duplicate_ref` for a batch refused as a whole; the answer for the use case's
/// failure.
pub async fn upsert(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<UpsertBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_import()?;
    let Json(body) = body?;
    let source = body
        .source
        .as_deref()
        .map(|text| parse("source", text, SourceId::parse))
        .transpose()?;
    let items = body
        .items
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(n, item)| item.reported(n))
        .collect::<Result<Vec<_>, _>>()?;
    let batch = ImportBatch::new(source, body.complete.unwrap_or(false), items)
        .map_err(yw_app::AppError::from)?;
    let report = state.app.upsert_items.execute(&actor, batch).await?;
    Ok(reply(StatusCode::OK, &UpsertAnswer::of(report)))
}
