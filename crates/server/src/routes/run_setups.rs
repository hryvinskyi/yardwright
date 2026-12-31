//! How the runs of a member's machine work, asked for and changed while the member looks at their
//! settings, the names of the files of a checkout, asked for while they write, and what a run can begin
//! from there, asked for while they start one; and that the checkout is to listen no more. The member asks
//! a checkout that listens in the browser (`/ui/api/run-listeners/{checkout}/asks`) and reads the answer
//! there, which the checkout gives with `PUT /v1/run-listeners/{checkout}/asks/{ask}`. What is sealed is
//! passed on both ways as it is: nothing here opens it, and no refusal and no log repeats it.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use yw_domain::ids::SetupAskId;
use yw_domain::item::SendingKey;
use yw_domain::run::setup::{SealedText, SetupAnswer, SetupDigest, SetupDraft, SetupWant};
use yw_domain::run::starts::SoughtPull;
use yw_domain::run::tree_files::SoughtName;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{checkout_in_path, parse, parse_required, required, setup_ask_in_path, shaped};
use crate::http::AppState;
use crate::ui::language::rule_words;
use crate::views::{Done, reply};

/// The most a body of `POST /ui/api/run-listeners/{checkout}/asks` holds, in bytes: room for the longest
/// [`SealedText`], and for one a little longer to be refused by its own rule.
pub const ASK_BODY_LIMIT: usize = 768 * 1024;

/// What can be asked.
const WANTS: &str = "it is 'read', 'change', 'sealed', 'files', 'starts' or 'end'";

/// What is wanted of a setup.
const WANTED: &str = "it has 'implementer', 'reviewer', 'profiles', 'pipeline', 'base', 'branch_prefix' and 'pull_request', and nothing else";

/// What a machine answers.
const ANSWER: &str = "it is 'stands' with the setup, its 'digest', what can be chosen and the changes 'made', 'closed' with 'no_file', 'unusable' or 'commands', 'refused' with why, 'sealed' with a sealed text, 'not_opened', 'files' with the 'names' of 5000 at most, 262144 bytes together, each a path inside the repository, and whether that is the 'whole' list, or 'starts' with the 'pulls' that were sought, 'listed' or 'unread' with why, the 'branches' and the 'runs' another can begin from, and whether 'all_branches' and 'all_runs' are told, or 'ends'";

/// The body of `POST /ui/api/run-listeners/{checkout}/asks`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskBody {
    want: Option<String>,
    /// The name the page gives to a `change`.
    key: Option<String>,
    /// The digest of the setup the member was shown, for `change`.
    seen: Option<String>,
    /// What they want of it, for `change`.
    wanted: Option<Value>,
    /// What only the machine can open, for `sealed`.
    sealed: Option<String>,
    /// What the names of the files are to hold, for `files`.
    sought: Option<String>,
    /// What the pull requests are to match, for `starts`.
    search: Option<String>,
}

/// The kinds of what can be asked.
enum Kind {
    Read,
    Change,
    Sealed,
    Files,
    Starts,
    End,
}

impl AskBody {
    fn want(self) -> Result<SetupWant, ApiError> {
        let kind = parse_required("want", self.want.as_deref(), |want| match want {
            "read" => Ok(Kind::Read),
            "change" => Ok(Kind::Change),
            "sealed" => Ok(Kind::Sealed),
            "files" => Ok(Kind::Files),
            "starts" => Ok(Kind::Starts),
            "end" => Ok(Kind::End),
            _ => Err(WANTS),
        })?;
        if self.search.is_some() && !matches!(kind, Kind::Starts) {
            let rule = "only an ask for 'starts' has one";
            return Err(ApiError::invalid_field("search", &rule));
        }
        match kind {
            Kind::Read => {
                self.has_nothing_of_a_change()?;
                self.has_nothing_sealed()?;
                self.has_nothing_sought()?;
                Ok(SetupWant::Read)
            }
            Kind::Change => {
                self.has_nothing_sealed()?;
                self.has_nothing_sought()?;
                self.change()
            }
            Kind::Sealed => {
                self.has_nothing_of_a_change()?;
                self.has_nothing_sought()?;
                let sealed = parse_required("sealed", self.sealed.as_deref(), SealedText::parse)?;
                Ok(SetupWant::Sealed { sealed })
            }
            Kind::Files => {
                self.has_nothing_of_a_change()?;
                self.has_nothing_sealed()?;
                let sought = self.sought.as_deref();
                let sought = sought.map(|sought| parse("sought", sought, SoughtName::parse));
                let sought = sought.transpose()?;
                Ok(SetupWant::Files { sought })
            }
            Kind::Starts => {
                self.has_nothing_of_a_change()?;
                self.has_nothing_sealed()?;
                self.has_nothing_sought()?;
                let search = self.search.as_deref();
                let search = search.map(|search| parse("search", search, SoughtPull::parse));
                let search = search.transpose()?;
                Ok(SetupWant::Starts { search })
            }
            Kind::End => {
                self.has_nothing_of_a_change()?;
                self.has_nothing_sealed()?;
                self.has_nothing_sought()?;
                Ok(SetupWant::End)
            }
        }
    }

    fn change(self) -> Result<SetupWant, ApiError> {
        let key = parse_required("key", self.key.as_deref(), SendingKey::parse)?;
        let seen = parse_required("seen", self.seen.as_deref(), SetupDigest::parse)?;
        let draft: SetupDraft = shaped("wanted", required("wanted", self.wanted)?, WANTED)?;
        let wanted = draft.parse().map_err(|refused| {
            ApiError::invalid_field(&format!("wanted.{}", refused.field), &refused)
                .with_detail("why", rule_words(&refused.why))
        })?;
        let wanted = Box::new(wanted);
        Ok(SetupWant::Change { key, seen, wanted })
    }

    fn has_nothing_of_a_change(&self) -> Result<(), ApiError> {
        let beside = [
            ("key", self.key.is_some()),
            ("seen", self.seen.is_some()),
            ("wanted", self.wanted.is_some()),
        ];
        match beside.into_iter().find(|(_, is_there)| *is_there) {
            Some((field, _)) => Err(ApiError::invalid_field(field, &"only a 'change' has one")),
            None => Ok(()),
        }
    }

    fn has_nothing_sealed(&self) -> Result<(), ApiError> {
        if self.sealed.is_some() {
            let rule = "only what is 'sealed' has one";
            return Err(ApiError::invalid_field("sealed", &rule));
        }
        Ok(())
    }

    fn has_nothing_sought(&self) -> Result<(), ApiError> {
        if self.sought.is_some() {
            let rule = "only an ask for 'files' has one";
            return Err(ApiError::invalid_field("sought", &rule));
        }
        Ok(())
    }
}

/// The answer of `POST /ui/api/run-listeners/{checkout}/asks`.
#[derive(Serialize)]
struct Asked {
    /// What the answer is read under.
    ask: SetupAskId,
}

/// The body of `PUT /v1/run-listeners/{checkout}/asks/{ask}`.
#[derive(Deserialize)]
pub struct AnswerBody {
    answer: Option<Value>,
}

/// The answer of `GET /ui/api/run-listeners/{checkout}/asks/{ask}`.
#[derive(Serialize)]
struct Read {
    /// `None` while the machine did not answer.
    answer: Option<SetupAnswer>,
}

/// Asks a checkout of the viewer's that listens how its runs work, to have them work otherwise, for
/// something that only the checkout can open, for the names of its files, for what a run can begin from
/// in it, or to listen no more.
///
/// # Errors
/// `invalid_request` for a segment that is no checkout token and for a field that breaks its rule;
/// the answer for the use case's refusal.
pub async fn ask(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<AskBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Path(segment) = path?;
    let checkout = checkout_in_path(&segment)?;
    let Json(body) = body?;
    let want = body.want()?;
    let ask = state.app.run_setups.ask(&actor, checkout, want).await?;
    Ok(reply(StatusCode::CREATED, &Asked { ask }))
}

/// What the checkout answered.
///
/// # Errors
/// `invalid_request` for a segment that is no checkout token; `not_found` for an ask that is gone, was
/// never there or is another member's.
pub async fn read(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path((checkout, ask)) = path?;
    let (checkout, ask) = (checkout_in_path(&checkout)?, setup_ask_in_path(&ask)?);
    let answer = state.app.run_setups.read(&actor, &checkout, ask)?;
    Ok(reply(StatusCode::OK, &Read { answer }))
}

/// Takes what a checkout of the caller's answers.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a segment that is no checkout token and for
/// an answer of another shape; `not_found` when nobody waits for it.
pub async fn answer(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
    body: Result<Json<AnswerBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path((checkout, ask)) = path?;
    let (checkout, ask) = (checkout_in_path(&checkout)?, setup_ask_in_path(&ask)?);
    let Json(body) = body?;
    let answer = shaped("answer", required("answer", body.answer)?, ANSWER)?;
    state
        .app
        .run_setups
        .answer(&actor, &checkout, ask, answer)?;
    Ok(reply(StatusCode::OK, &Done {}))
}
