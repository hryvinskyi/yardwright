//! The current questions and responses of the signed-in member.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use yw_app::use_cases::{RunQuestion, RunQuestionHold};
use yw_domain::ids::ItemId;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::item_in_path;
use crate::http::AppState;
use crate::views::reply;

#[derive(Serialize)]
struct QuestionView {
    item: ItemId,
    run: String,
    turn: u32,
    question: String,
    answer: Option<String>,
}

impl From<RunQuestion> for QuestionView {
    fn from(value: RunQuestion) -> Self {
        Self {
            item: value.item,
            run: value.run,
            turn: value.turn,
            question: value.question,
            answer: value.answer,
        }
    }
}

#[derive(Serialize)]
struct QuestionsView {
    questions: Vec<QuestionView>,
}

/// Lists the questions still waiting on this member.
///
/// # Errors
/// The caller is not a signed-in person or the store failed.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let questions = state.app.run_questions.list(&actor).await?;
    Ok(reply(
        StatusCode::OK,
        &QuestionsView {
            questions: questions.into_iter().map(QuestionView::from).collect(),
        },
    ))
}

/// The member's response to the question named in the route.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerBody {
    answer: String,
}

#[derive(Serialize)]
struct Saved {
    ok: bool,
}

/// Queues the answer for the run.
///
/// # Errors
/// The path or body is invalid, the question has ended, the answer differs from the one already
/// recorded, the caller cannot make this change, or the store failed.
pub async fn answer(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String, u32)>, PathRejection>,
    body: Result<Json<AnswerBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Path((item, run, turn)) = path?;
    let item = item_in_path(&item)?;
    let question = RunQuestionHold::parse(&run, turn)
        .map_err(|error| ApiError::invalid_field("run_question", &error))?;
    let Json(body) = body?;
    state
        .app
        .run_questions
        .answer(&actor, item, &question, body.answer.into())
        .await?;
    Ok(reply(StatusCode::OK, &Saved { ok: true }))
}
