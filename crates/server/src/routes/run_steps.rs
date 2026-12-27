//! `POST /v1/runs/{run}/steps`: the steps of the agents of a member's run, sent by its machine.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_domain::run::step::RunStep;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{can_be_kept, required, run_in_path};
use crate::http::AppState;
use crate::views::reply;

/// The most steps of one request.
const STEPS_AT_ONCE: usize = 100;

/// The body of `POST /v1/runs/{run}/steps`.
#[derive(Deserialize)]
pub struct StepsBody {
    steps: Option<Vec<RunStep>>,
}

impl StepsBody {
    fn steps(self) -> Result<Vec<RunStep>, ApiError> {
        let steps = required("steps", self.steps)?;
        if steps.len() > STEPS_AT_ONCE {
            let most = format!("at most {STEPS_AT_ONCE} steps are sent at once");
            return Err(ApiError::invalid_field("steps", &most));
        }
        if !steps.iter().all(|step| can_be_kept(step.at)) {
            let when = "a step was done between the years 1678 and 2261";
            return Err(ApiError::invalid_field("steps.at", &when));
        }
        Ok(steps)
    }
}

#[derive(Serialize)]
struct StepsAnswer {
    /// The number of the last step taken; the next one goes on from it.
    after: u64,
    /// Whether no more are taken: the run has as many as are kept of one.
    full: bool,
}

/// Takes the steps of a member's run that go on from the last one taken. With none, it answers how
/// far they were taken.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a key yw does not make, for a step that
/// breaks a rule and for too many at once; `not_found` for a run nobody reported and for another
/// member's.
pub async fn steps(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<StepsBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let run = run_in_path(&segment)?;
    let Json(body) = body?;
    let taken = state.app.run_steps.take(&actor, run, body.steps()?).await?;
    Ok(reply(
        StatusCode::OK,
        &StepsAnswer {
            after: taken.after,
            full: taken.full,
        },
    ))
}
