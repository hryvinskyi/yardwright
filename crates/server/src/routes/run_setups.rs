//! How the runs of a member's machine work, asked for and changed while the member looks at their
//! settings, the names of the files of a checkout, asked for while they write, and what a run can begin
//! from there, asked for while they start one; what the checkout has of candidates, and what it is to do about
//! them; and that it is to listen no more. The member asks a checkout that listens in the browser
//! (`/ui/api/run-listeners/{checkout}/asks`) and reads the answer there, which the checkout gives with
//! `PUT /v1/run-listeners/{checkout}/asks/{ask}`. What is sealed is passed on both ways as it is: nothing here
//! opens it. No refusal and no log repeats an ask or an answer.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::de::DeserializeOwned;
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
const WANTS: &str = "it is 'read', 'change', 'sealed', 'files', 'starts', 'candidates' or 'end'";

/// What is wanted of a setup.
const WANTED: &str = "it has 'implementer', 'reviewer', 'profiles', 'pipeline', 'base', 'branch_prefix' and 'pull_request', and nothing else";

/// What is asked about candidates.
const CANDIDATES: &str = "it has what to 'do': 'look', also at a 'candidate', 'report' on a 'candidate', or, under a 'key', 'check' the 'changes' of a 'scenario', 'listed' or up to 500 'branches', each once, 'again' a 'candidate', and 'how', 'go_on', 'all_over' or 'without' the changes at some places, 'stop', 'propose', 'tell' or 'remove' a 'candidate', or 'publish' the 'proposal' of a 'candidate'";

/// What a machine answers.
const ANSWER: &str = "it is 'stands' with the setup, its 'digest', what can be chosen and the changes 'made', 'closed' with 'no_file', 'unusable' or 'commands', 'refused' with why, 'sealed' with a sealed text, 'not_opened', 'files' with the 'names' of 5000 at most, 262144 bytes together, each a path inside the repository, and whether that is the 'whole' list, or 'starts' with the 'pulls' that were sought, 'listed' or 'unread' with why, the 'branches' and the 'runs' another can begin from, and whether 'all_branches' and 'all_runs' are told, 'candidates' with what is 'here', the 'report' on one, 'began', 'stops', 'over' or 'refused' with why, or 'ends'";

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
    /// What is asked about candidates, for `candidates`.
    candidates: Option<Value>,
}

/// The fields that some kind takes beside `want`, each with the rule that keeps it from the others.
const FIELDS: [(&str, &str, IsThere); 7] = [
    ("search", "only an ask for 'starts' has one", |body| {
        body.search.is_some()
    }),
    ("key", "only a 'change' has one", |body| body.key.is_some()),
    ("seen", "only a 'change' has one", |body| {
        body.seen.is_some()
    }),
    ("wanted", "only a 'change' has one", |body| {
        body.wanted.is_some()
    }),
    ("sealed", "only what is 'sealed' has one", |body| {
        body.sealed.is_some()
    }),
    ("sought", "only an ask for 'files' has one", |body| {
        body.sought.is_some()
    }),
    (
        "candidates",
        "only an ask about 'candidates' has one",
        |body| body.candidates.is_some(),
    ),
];

/// Whether a body has some field.
type IsThere = fn(&AskBody) -> bool;

/// The kinds of what can be asked.
enum Kind {
    Read,
    Change,
    Sealed,
    Files,
    Starts,
    Candidates,
    End,
}

impl Kind {
    /// The fields it takes beside `want`.
    const fn fields(&self) -> &'static [&'static str] {
        match self {
            Self::Read | Self::End => &[],
            Self::Change => &["key", "seen", "wanted"],
            Self::Sealed => &["sealed"],
            Self::Files => &["sought"],
            Self::Starts => &["search"],
            Self::Candidates => &["candidates"],
        }
    }
}

impl AskBody {
    fn want(self) -> Result<SetupWant, ApiError> {
        let kind = parse_required("want", self.want.as_deref(), |want| match want {
            "read" => Ok(Kind::Read),
            "change" => Ok(Kind::Change),
            "sealed" => Ok(Kind::Sealed),
            "files" => Ok(Kind::Files),
            "starts" => Ok(Kind::Starts),
            "candidates" => Ok(Kind::Candidates),
            "end" => Ok(Kind::End),
            _ => Err(WANTS),
        })?;
        self.has_only(kind.fields())?;
        match kind {
            Kind::Read => Ok(SetupWant::Read),
            Kind::Change => self.change(),
            Kind::Sealed => {
                let sealed = parse_required("sealed", self.sealed.as_deref(), SealedText::parse)?;
                Ok(SetupWant::Sealed { sealed })
            }
            Kind::Files => {
                let sought = self.sought.as_deref();
                let sought = sought.map(|sought| parse("sought", sought, SoughtName::parse));
                let sought = sought.transpose()?;
                Ok(SetupWant::Files { sought })
            }
            Kind::Starts => {
                let search = self.search.as_deref();
                let search = search.map(|search| parse("search", search, SoughtPull::parse));
                let search = search.transpose()?;
                Ok(SetupWant::Starts { search })
            }
            Kind::Candidates => {
                let candidates = required("candidates", self.candidates)?;
                let candidates = unrepeated("candidates", candidates, CANDIDATES)?;
                Ok(SetupWant::Candidates { candidates })
            }
            Kind::End => Ok(SetupWant::End),
        }
    }

    /// Refuses the first field that is there and not among `taken`.
    fn has_only(&self, taken: &[&str]) -> Result<(), ApiError> {
        let mut others = FIELDS
            .iter()
            .filter(|(field, _, is_there)| !taken.contains(field) && is_there(self));
        match others.next() {
            Some((field, rule, _)) => Err(ApiError::invalid_field(field, rule)),
            None => Ok(()),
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
}

/// The field's JSON read as a `T`, or the refusal naming the field and `rule`. What the reading said can hold a
/// part of the value, so it is told nowhere.
fn unrepeated<T: DeserializeOwned>(field: &str, value: Value, rule: &str) -> Result<T, ApiError> {
    serde_json::from_value(value).map_err(|_| ApiError::invalid_field(field, &rule))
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
/// in it, for something about its candidates, or to listen no more.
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
    let answer = unrepeated("answer", required("answer", body.answer)?, ANSWER)?;
    state
        .app
        .run_setups
        .answer(&actor, &checkout, ask, answer)?;
    Ok(reply(StatusCode::OK, &Done {}))
}
