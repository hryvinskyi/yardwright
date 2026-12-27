//! `GET /v1/runs/capabilities`, `PUT /v1/runs/{run}` and `POST /v1/runs/{run}/steps`: what the server
//! does for the managed runs of members' machines, what a machine reports of one, and the steps of
//! its agents.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use yw_domain::run::pipeline::{PipelineName, PipelinePlace};
use yw_domain::run::spending::{Amount, Measure, RunSpending};
use yw_domain::run::step::RunStep;
use yw_domain::run::story::{PublishedStory, Story};
use yw_domain::run::view::{Picture, PictureDigest, PngSize, ShownView, ViewName};
use yw_domain::run::{
    ChecksTally, RunItem, RunItems, RunKey, RunReason, RunReport, RunStanding, RunState,
};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{
    MAX_RECORD_ID, MachineBody, can_be_kept, item_in_body, parse, parse_required, required,
    run_in_path, shaped, time_in_body,
};
use crate::http::AppState;
use crate::views::reply;

#[derive(Serialize)]
struct Capabilities {
    /// Whether a run can claim work under a worktree of a member's pool.
    pool: bool,
}

/// What the server does for a managed run, asked before the run counts on it.
///
/// # Errors
/// `forbidden` for an integration.
pub async fn capabilities(Authed(actor): Authed) -> Result<Response, ApiError> {
    actor.require_person()?;
    Ok(reply(StatusCode::OK, &Capabilities { pool: true }))
}

/// The body of `PUT /v1/runs/{run}`.
#[derive(Deserialize)]
pub struct ReportBody {
    seq: Option<u64>,
    items: Option<Vec<ItemBody>>,
    state: Option<String>,
    held_up: Option<bool>,
    round: Option<u32>,
    checks: Option<ChecksBody>,
    reason: Option<String>,
    machine: Option<MachineBody>,
    spending: Option<SpendingBody>,
    story: Option<Value>,
    pipeline: Option<Value>,
}

#[derive(Deserialize)]
struct ItemBody {
    item: Option<u64>,
    claimed_at: Option<String>,
}

#[derive(Deserialize)]
struct ChecksBody {
    passed: Option<u32>,
    total: Option<u32>,
}

#[derive(Deserialize)]
struct SpendingBody {
    time_ms: Option<MeasureBody>,
    cost_micros: Option<MeasureBody>,
    tokens: Option<MeasureBody>,
    fixes: Option<MeasureBody>,
}

#[derive(Deserialize)]
struct MeasureBody {
    taken: Option<u64>,
    partial: Option<bool>,
    limit: Option<u64>,
}

impl ItemBody {
    fn item(&self) -> Result<RunItem, ApiError> {
        let claimed_at = self
            .claimed_at
            .as_deref()
            .map(|text| parse("items.claimed_at", text, time_in_body))
            .transpose()?;
        Ok(RunItem {
            item: item_in_body("items.item", self.item)?,
            claimed_at,
        })
    }
}

impl ChecksBody {
    fn tally(&self) -> Result<ChecksTally, ApiError> {
        ChecksTally::new(
            required("checks.passed", self.passed)?,
            required("checks.total", self.total)?,
        )
        .map_err(|error| ApiError::invalid_field("checks", &error))
    }
}

impl SpendingBody {
    fn spending(self) -> Result<RunSpending, ApiError> {
        Ok(RunSpending {
            time_ms: measure("spending.time_ms", self.time_ms)?,
            cost_micros: measure("spending.cost_micros", self.cost_micros)?,
            tokens: measure("spending.tokens", self.tokens)?,
            fixes: measure("spending.fixes", self.fixes)?,
        })
    }
}

/// The measure under `field` of the body.
fn measure(field: &str, body: Option<MeasureBody>) -> Result<Measure, ApiError> {
    let body = required(field, body)?;
    Ok(Measure {
        taken: required(&format!("{field}.taken"), body.taken)?.into(),
        partial: body.partial.unwrap_or(false),
        limit: body.limit.map(Amount::from),
    })
}

/// The story under `story` of the body.
fn story(told: Value) -> Result<PublishedStory, ApiError> {
    let rule = format!(
        "it has a 'title' of at most {} characters, a 'why' of at most {} or 'changes', at most {} \
         of at most {} each, the 'checks' that passed, at most {} of at most {} each, how many \
         'more_checks' did, the 'pull' request, written '<owner>/<name>#<number>', and whether it \
         is 'shared'; it shows at most {} 'views', each with a 'name' of its own, 1 to {} lowercase \
         letters, digits and '-', a 'caption' of at most {}, a picture 'before' and one 'after' or \
         why that is 'missing', at most {}, or it says under 'no_views' in at most {} why there are \
         none; a picture is a PNG with its 'sha256', 'width' and 'height', at most {} each, 'size' \
         in bytes, at most {}, and 'commit'; each text is one line and holds no character that a \
         reader is not shown",
        Story::MAX_TITLE_CHARS,
        Story::MAX_WHY_CHARS,
        Story::MAX_CHANGES,
        Story::MAX_CHANGE_CHARS,
        Story::MAX_CHECKS,
        Story::MAX_CHECK_CHARS,
        Story::MAX_VIEWS,
        ViewName::MAX_CHARS,
        ShownView::MAX_CAPTION_CHARS,
        ShownView::MAX_MISSING_CHARS,
        Story::MAX_NO_VIEWS_CHARS,
        PngSize::MAX_SIDE,
        Picture::MAX_BYTES,
    );
    shaped("story", told, &rule)
}

/// The place under `pipeline` of the body.
fn pipeline(told: Value) -> Result<PipelinePlace, ApiError> {
    let rule = format!(
        "it has the 'name' of the pipeline, the 'step' the run stands on, the 'number' of that step, \
         counted from 1, and how many steps the pipeline has under 'of', at most {}; both names are \
         1 to {} lowercase letters, digits and '-', and begin with a letter or a digit",
        PipelinePlace::MAX_STEPS,
        PipelineName::MAX_CHARS,
    );
    shaped("pipeline", told, &rule)
}

impl ReportBody {
    fn report(self) -> Result<RunReport, ApiError> {
        let seq = required("seq", self.seq)?;
        if seq > MAX_RECORD_ID {
            return Err(ApiError::invalid_field("seq", &"the number is too large"));
        }
        let items = required("items", self.items)?
            .iter()
            .map(ItemBody::item)
            .collect::<Result<_, _>>()?;
        Ok(RunReport {
            seq,
            standing: RunStanding {
                state: parse_required("state", self.state.as_deref(), RunState::parse)?,
                held_up: self.held_up.unwrap_or(false),
                round: required("round", self.round)?,
                checks: self.checks.map(|checks| checks.tally()).transpose()?,
            },
            reason: self
                .reason
                .as_deref()
                .map(|text| parse("reason", text, RunReason::parse))
                .transpose()?,
            items: RunItems::new(items)
                .map_err(|error| ApiError::invalid_field("items", &error))?,
            machine: self
                .machine
                .as_ref()
                .map(MachineBody::machine)
                .transpose()?,
            spending: self.spending.map(SpendingBody::spending).transpose()?,
            story: self.story.map(story).transpose()?,
            pipeline: self.pipeline.map(pipeline).transpose()?,
        })
    }
}

#[derive(Serialize)]
struct TakenAnswer {
    /// The number of the report kept now.
    seq: u64,
    /// Whether that is the one just sent.
    taken: bool,
    /// The pictures of its story that are to be sent now; absent when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    wanted: Vec<PictureDigest>,
}

/// Takes what a member's machine says of a run of theirs.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a key yw does not make and for a field
/// that breaks its rule; `not_found` for another member's run and for an unknown item.
pub async fn report(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<ReportBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let run: RunKey = run_in_path(&segment)?;
    let Json(body) = body?;
    let answer = state
        .app
        .reported_runs
        .report(&actor, run, body.report()?)
        .await?;
    Ok(reply(
        StatusCode::OK,
        &TakenAnswer {
            seq: answer.seq,
            taken: answer.taken,
            wanted: answer.wanted,
        },
    ))
}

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
