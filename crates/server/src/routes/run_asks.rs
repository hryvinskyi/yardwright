//! What a member asks of the machine of a run of theirs while they look at the run: what its programs
//! printed, the trees in which its work can be looked at, the names of the files it is in, those that
//! conflict with its base, and that the work it left is deleted. The member asks in the browser
//! (`/ui/api/runs/{run}/asks`) and reads the answer there, which the machine gives with
//! `PUT /v1/runs/{run}/asks/{ask}` once a listening checkout on it was given the ask.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use yw_domain::commit::CommitSha;
use yw_domain::ids::RunAskId;
use yw_domain::run::ask::{MachineAnswer, RunWant};
use yw_domain::run::tree_files::SoughtName;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{parse, parse_required, required, run_ask_in_path, run_in_path, shaped};
use crate::http::AppState;
use crate::views::{Done, reply};

/// What can be asked.
const WANTS: &str =
    "it is 'outputs', 'trees', 'open_tree', 'close_tree', 'files', 'conflicts' or 'delete_work'";

/// What names a part of an output.
const WANTED: &str = "it has the 'number' of an output, from 1, and a 'place': 'end', or 'before' or 'after' a number of bytes from its beginning";

/// What the outputs of a run are.
const OUTPUTS: &str = "they are 200 at most in the order of their numbers, each with its 'number', 'program', 'stage', 'round', 'stream', 'size', 'began_at', 'ended_at' and 'end'";

/// What a part of an output is.
const PART: &str = "it has the 'number' of its output, the places 'from' and 'to' in bytes, 262144 apart at most, and the 'text' between them";

/// What the trees of a run are.
const TREES: &str = "they are the path of the run's 'own', if it has one, and the 'opened' one with its 'standing' and what belongs to that; a path is absolute, on one line and 4096 bytes at most";

/// What the files of a run are.
const FILES: &str = "it has the 'names' of 5000 files at most, 262144 bytes together, each a path inside the repository, and whether that is the 'whole' list";

/// What conflicts between the branch of a run and its base.
const CONFLICTS: &str = "its 'standing' is 'reckoning', 'none', 'in_files' with the 'files' as a run's files are told, 'unnamed', or 'unknown' with why";

/// What became of the work of a run.
const DELETION: &str = "its 'standing' is 'deleting', 'deleted', 'only_here' with the 'tip' of the branch, the first 'commits' and how many 'more', or 'kept' with why";

/// The body of `POST /ui/api/runs/{run}/asks`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskBody {
    want: Option<String>,
    /// The part of an output, for `outputs`.
    part: Option<Value>,
    /// What the names of the files are to hold, for `files`.
    sought: Option<String>,
    /// The commit whose loss the member agreed to, for `delete_work`.
    loses: Option<String>,
}

impl AskBody {
    fn want(self) -> Result<RunWant, ApiError> {
        let part = self.part.map(|part| shaped("part", part, WANTED));
        let part = part.transpose()?;
        let sought = self.sought.as_deref();
        let sought = sought.map(|sought| parse("sought", sought, SoughtName::parse));
        let sought = sought.transpose()?;
        let loses = self.loses.as_deref();
        let loses = loses.map(|commit| parse("loses", commit, CommitSha::parse));
        let loses = loses.transpose()?;
        let (has_part, has_sought, has_loses) = (part.is_some(), sought.is_some(), loses.is_some());
        let want = parse_required("want", self.want.as_deref(), |want| match want {
            "outputs" => Ok(RunWant::Outputs { part }),
            "trees" => Ok(RunWant::Trees),
            "open_tree" => Ok(RunWant::OpenTree),
            "close_tree" => Ok(RunWant::CloseTree),
            "files" => Ok(RunWant::Files { sought }),
            "conflicts" => Ok(RunWant::Conflicts),
            "delete_work" => Ok(RunWant::DeleteWork { loses }),
            _ => Err(WANTS),
        })?;
        if has_part && !matches!(want, RunWant::Outputs { .. }) {
            return Err(ApiError::invalid_field(
                "part",
                &"only an ask for 'outputs' has one",
            ));
        }
        if has_sought && !matches!(want, RunWant::Files { .. }) {
            return Err(ApiError::invalid_field(
                "sought",
                &"only an ask for 'files' has one",
            ));
        }
        if has_loses && !matches!(want, RunWant::DeleteWork { .. }) {
            return Err(ApiError::invalid_field(
                "loses",
                &"only an ask for 'delete_work' has one",
            ));
        }
        Ok(want)
    }
}

/// The answer of `POST /ui/api/runs/{run}/asks`.
#[derive(Serialize)]
struct Asked {
    /// What the answer is read under.
    ask: RunAskId,
}

/// The body of `PUT /v1/runs/{run}/asks/{ask}`: the outputs, the trees, the files, what conflicts or
/// what became of the work.
#[derive(Deserialize)]
pub struct AnswerBody {
    outputs: Option<Value>,
    part: Option<Value>,
    trees: Option<Value>,
    files: Option<Value>,
    conflicts: Option<Value>,
    deletion: Option<Value>,
}

impl AnswerBody {
    fn answer(self) -> Result<MachineAnswer, ApiError> {
        if let Some(trees) = self.trees {
            let trees = shaped("trees", trees, TREES)?;
            return Ok(MachineAnswer::Trees { trees });
        }
        if let Some(files) = self.files {
            let files = shaped("files", files, FILES)?;
            return Ok(MachineAnswer::Files { files });
        }
        if let Some(conflicts) = self.conflicts {
            let conflicts = shaped("conflicts", conflicts, CONFLICTS)?;
            return Ok(MachineAnswer::Conflicts { conflicts });
        }
        if let Some(deletion) = self.deletion {
            let deletion = shaped("deletion", deletion, DELETION)?;
            return Ok(MachineAnswer::Deletion { deletion });
        }
        let part = self.part.map(|part| shaped("part", part, PART));
        Ok(MachineAnswer::Outputs {
            outputs: shaped("outputs", required("outputs", self.outputs)?, OUTPUTS)?,
            part: part.transpose()?,
        })
    }
}

/// The answer of `GET /ui/api/runs/{run}/asks/{ask}`.
#[derive(Serialize)]
struct Read {
    /// `None` while the machine did not answer.
    answer: Option<MachineAnswer>,
}

/// Asks something of the machine of the viewer's run.
///
/// # Errors
/// `invalid_request` for a key yw does not make and for what cannot be asked; `not_found` for a run
/// nobody reported and for another member's; `nobody_listens` when no checkout listens on the run's
/// machine; `files_unsupported` when none of those that do can name its files, and `starts_unsupported`
/// when none can tell its conflicts or delete its work; `run_not_over` and `run_pull_open` for work that is
/// still needed.
pub async fn ask(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<AskBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Path(segment) = path?;
    let run = run_in_path(&segment)?;
    let Json(body) = body?;
    let ask = state.app.run_asking.ask(&actor, run, body.want()?).await?;
    Ok(reply(StatusCode::CREATED, &Asked { ask }))
}

/// What the machine answered.
///
/// # Errors
/// `invalid_request` for a key yw does not make; `not_found` for an ask that is gone, was never there
/// or is another member's.
pub async fn read(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path((run, ask)) = path?;
    let (run, ask) = (run_in_path(&run)?, run_ask_in_path(&ask)?);
    let answer = state.app.run_asking.read(&actor, &run, ask)?;
    Ok(reply(StatusCode::OK, &Read { answer }))
}

/// Takes what the machine of the caller's run answers.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a key yw does not make and for an answer
/// that breaks a rule; `not_found` when nobody waits for it.
pub async fn answer(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
    body: Result<Json<AnswerBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path((run, ask)) = path?;
    let (run, ask) = (run_in_path(&run)?, run_ask_in_path(&ask)?);
    let Json(body) = body?;
    let answer = body.answer()?;
    state.app.run_asking.answer(&actor, &run, ask, answer)?;
    Ok(reply(StatusCode::OK, &Done {}))
}
