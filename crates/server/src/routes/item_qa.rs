//! What a check of an item's work came to, told by the member who made it.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_app::use_cases::TellQaInput;
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::item::{HoldText, QaReport, QaResult, QaSummary};

use super::item_work::path_item;
use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{parse, parse_required};
use crate::http::AppState;
use crate::views::items::QaOutcomeView;
use crate::views::reply;

/// The body of `POST /v1/items/{id}/qa`: the result and the summary, and beside them the commit that
/// was checked and what a person has to decide, each when there is one to name.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QaBody {
    result: Option<String>,
    commit: Option<String>,
    summary: Option<String>,
    needs_person: Option<String>,
}

#[derive(Serialize)]
struct QaAnswer {
    item: ItemId,
    outcome: QaOutcomeView,
    existing: bool,
}

/// Records what a check of the item's work came to: `201` with the outcome, or `200` with
/// `existing: true` when the item has the very outcome already and nothing came of it yet. The stage
/// stays; with `needs_person` the item is held for a person.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` naming a missing or invalid field;
/// `qa_not_accepted` (`409`) for an open or dropped item; `not_found`.
pub async fn tell(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<QaBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let Json(body) = body?;
    let report = QaReport {
        result: parse_required("result", body.result.as_deref(), QaResult::parse)?,
        commit: body
            .commit
            .map(|text| parse("commit", &text, CommitSha::parse))
            .transpose()?,
        summary: parse_required("summary", body.summary.as_deref(), QaSummary::parse)?,
        needs_person: body
            .needs_person
            .map(|text| parse("needs_person", &text, HoldText::parse))
            .transpose()?,
    };
    let told = state
        .app
        .tell_qa
        .execute(&actor, TellQaInput { item, report })
        .await?;
    let status = if told.existing {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok(reply(
        status,
        &QaAnswer {
            item: told.item,
            outcome: QaOutcomeView::of(told.outcome),
            existing: told.existing,
        },
    ))
}
