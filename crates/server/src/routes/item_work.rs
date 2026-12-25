//! The changes a member makes to a work item — its fields, its place in the queue, its holds, notes,
//! stage, links and evidence, and dropping it — and its history. Each route names the item by its
//! local id in the path, refuses a body field it does not know, and answers what the change made.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Deserializer, Serialize};

use time::OffsetDateTime;
use yw_app::paging::HistoryCursor;
use yw_app::records::SourceKey;
use yw_app::use_cases::{
    AddNoteInput, DependencyChange, DropItemInput, EditItemInput, EditedItem, GiveEvidenceInput,
    HoldAsk, HoldItemInput, HoldMade, LiftHoldInput, LinkItemsInput, MoveItemInput, MoveTo,
    PublishOutcome, RunNote, RunNoteKind, RunQuestionHold, SetStageInput, UnlinkItemsInput,
};
use yw_domain::commit::CommitSha;
use yw_domain::ids::{HoldId, ItemId, NoteId};
use yw_domain::item::{
    ChangeReason, DropReason, Environment, Evidence, FieldChange, FieldEdit, HoldText, ItemState,
    LinkKind, NoteText, Priority, Reaches, Severity, Stage, Summary, Title, UntilCommit,
};
use yw_domain::repo::RepoId;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{
    hold_in_path, item_in_body, item_in_path, parse, parse_required, record_id_text, required,
};
use crate::http::AppState;
use crate::routes::pages::{asked, fitted};
use crate::versions::ClientReads;
use crate::views::items::{HistoryPageView, HoldView, LIST_ANSWER_LIMIT, LinkView};
use crate::views::tracker::IssueView;
use crate::views::{ItemView, reply};

/// A field a body may set to `null`: absent is `None`, `null` is `Some(None)`.
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}

/// The required reason of a change.
fn reason(text: Option<&str>) -> Result<ChangeReason, ApiError> {
    parse_required("reason", text, ChangeReason::parse)
}

/// The optional key of a scripted write.
fn source_key(text: Option<&str>) -> Result<Option<SourceKey>, ApiError> {
    text.map(|text| parse("source_key", text, SourceKey::parse))
        .transpose()
}

/// The body of `PATCH /v1/items/{id}`. A listed field set to `null` loses its value, and a `parent`
/// set to `null` takes the item out of what it is part of; with `only_from_parent`, `parent` changes
/// only while the item is part of that one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditBody {
    title: Option<String>,
    priority: Option<u8>,
    #[serde(default, deserialize_with = "nullable")]
    severity: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    module: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    environment: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    work_type: Option<Option<String>>,
    summary: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    parent: Option<Option<u64>>,
    only_from_parent: Option<u64>,
    reason: Option<String>,
}

/// A name given for a field that may have no value.
fn named(edit: Option<Option<String>>) -> Option<FieldEdit<String>> {
    edit.map(|name| name.map_or(FieldEdit::Clear, FieldEdit::Set))
}

#[derive(Serialize)]
struct EditedAnswer {
    item: EditedView,
    changes: Vec<FieldChange>,
}

/// An item's fields after an edit.
#[derive(Serialize)]
struct EditedView {
    id: ItemId,
    title: Title,
    priority: Priority,
    stage: Stage,
    severity: Option<Severity>,
    module: Option<String>,
    environment: Option<String>,
    work_type: Option<String>,
    summary: Summary,
    parent: Option<ItemId>,
}

impl EditedView {
    fn of(state: ItemState) -> Self {
        Self {
            id: state.id,
            title: state.title,
            priority: state.priority,
            stage: state.stage,
            severity: state.severity,
            module: state.module.map(|name| name.as_str().to_owned()),
            environment: state.environment.map(|name| name.as_str().to_owned()),
            work_type: state.work_type.map(|name| name.as_str().to_owned()),
            summary: state.summary,
            parent: state.parent,
        }
    }
}

/// Changes the item's fields, for a reason: `200` with the item and each field that changed, its
/// value before and after. A listed field takes only a name the project's settings list for it.
///
/// # Errors
/// `forbidden` for an integration; `invalid_json` for a field the body does not take;
/// `invalid_request` naming a missing reason or an invalid value; `unknown_module`,
/// `unknown_environment` or `unknown_work_type` naming the allowed names; `own_parent` for an item
/// made part of itself and `parent_cycle` (`409`) for one made part of its own subtask;
/// `not_found`.
pub async fn edit(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<EditBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let Json(body) = body?;
    let mut input = EditItemInput::new(item, reason(body.reason.as_deref())?);
    input.title = body
        .title
        .as_deref()
        .map(|text| parse("title", text, Title::parse))
        .transpose()?;
    input.priority = body
        .priority
        .map(|number| {
            Priority::new(number).map_err(|reason| ApiError::invalid_field("priority", &reason))
        })
        .transpose()?;
    input.severity = body
        .severity
        .map(|severity| {
            severity
                .as_deref()
                .map(|text| parse("severity", text, Severity::parse))
                .transpose()
                .map(|parsed| parsed.map_or(FieldEdit::Clear, FieldEdit::Set))
        })
        .transpose()?;
    input.module = named(body.module);
    input.environment = named(body.environment);
    input.work_type = named(body.work_type);
    input.summary = body
        .summary
        .as_deref()
        .map(|text| parse("summary", text, Summary::parse))
        .transpose()?;
    input.parent = body
        .parent
        .map(|parent| {
            parent
                .map(|number| item_in_body("parent", Some(number)))
                .transpose()
                .map(|parent| parent.map_or(FieldEdit::Clear, FieldEdit::Set))
        })
        .transpose()?;
    input.only_from_parent = body
        .only_from_parent
        .map(|number| item_in_body("only_from_parent", Some(number)))
        .transpose()?;
    let EditedItem {
        state: item,
        changes,
    } = state.app.edit_item.execute(&actor, input).await?;
    Ok(reply(
        StatusCode::OK,
        &EditedAnswer {
            item: EditedView::of(item),
            changes,
        },
    ))
}

/// The body of `POST /v1/items/{id}/move`: one place, and the reason.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveBody {
    before: Option<u64>,
    after: Option<u64>,
    top: Option<bool>,
    bottom: Option<bool>,
    reason: Option<String>,
}

impl MoveBody {
    /// The one place the body names.
    fn place(&self) -> Result<MoveTo, ApiError> {
        let mut places = Vec::new();
        if let Some(id) = self.before {
            places.push(("before", MoveTo::Before(item_in_body("before", Some(id))?)));
        }
        if let Some(id) = self.after {
            places.push(("after", MoveTo::After(item_in_body("after", Some(id))?)));
        }
        if self.top == Some(true) {
            places.push(("top", MoveTo::Top));
        }
        if self.bottom == Some(true) {
            places.push(("bottom", MoveTo::Bottom));
        }
        match places.as_slice() {
            [(_, place)] => Ok(*place),
            [] => Err(ApiError::invalid_field("before", &ONE_PLACE)),
            [_, (second, _), ..] => Err(ApiError::invalid_field(second, &ONE_PLACE)),
        }
    }
}

/// The rule of a move's place.
const ONE_PLACE: &str = "a move names one place: before or after an item, the top or the bottom";

#[derive(Serialize)]
struct MovedAnswer {
    item: ItemId,
    /// Whether the item's place changed.
    moved: bool,
}

/// Moves the item before or after another, or to the top or the bottom of the queue, for a
/// reason.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for no place, two places or a missing
/// reason; `item_not_open` for an item that is not open; `not_found`.
pub async fn move_item(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<MoveBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let Json(body) = body?;
    let input = MoveItemInput {
        item,
        to: body.place()?,
        reason: reason(body.reason.as_deref())?,
    };
    let moved = state.app.move_item.execute(&actor, input).await?;
    Ok(reply(
        StatusCode::OK,
        &MovedAnswer {
            item: moved.item,
            moved: moved.before != moved.after,
        },
    ))
}

/// The body of `POST /v1/items/{id}/holds`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoldBody {
    until: Option<UntilBody>,
    text: Option<String>,
    source_key: Option<String>,
}

/// What a hold waits for, tagged by `kind`.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum UntilBody {
    /// Another item reaching a point.
    UntilItem {
        item: Option<u64>,
        reaches: Option<String>,
    },
    /// A commit deployed to an environment.
    UntilCommit {
        repo: Option<String>,
        commit: Option<String>,
        environment: Option<String>,
    },
    /// A person's decision.
    NeedsPerson {},
}

impl UntilBody {
    fn wait(self) -> Result<HoldAsk, ApiError> {
        Ok(match self {
            Self::UntilItem { item, reaches } => HoldAsk::UntilItem {
                item: item_in_body("until.item", item)?,
                reaches: parse_required("until.reaches", reaches.as_deref(), Reaches::parse)?,
            },
            Self::UntilCommit {
                repo,
                commit,
                environment,
            } => HoldAsk::UntilCommit(UntilCommit {
                repo: parse_required("until.repo", repo.as_deref(), RepoId::parse)?,
                commit: parse_required("until.commit", commit.as_deref(), CommitSha::parse)?,
                environment: parse_required(
                    "until.environment",
                    environment.as_deref(),
                    Environment::parse,
                )?,
            }),
            Self::NeedsPerson {} => HoldAsk::NeedsPerson,
        })
    }
}

#[derive(Serialize)]
#[serde(tag = "recorded", rename_all = "snake_case")]
enum HoldAnswer {
    Hold { hold: HoldView, existing: bool },
    Dependency { dependency: Box<DependencyView> },
}

#[derive(Serialize)]
struct DependencyView {
    item: ItemView,
    blocked_by: ItemView,
    changed: bool,
}

impl DependencyView {
    fn of(change: DependencyChange) -> Self {
        Self {
            item: ItemView::of(change.item),
            blocked_by: ItemView::of(change.blocked_by),
            changed: change.changed,
        }
    }
}

/// Holds the item until another item's work is merged or deployed, a commit is deployed, or a
/// person lifts the hold: `201` with the hold, `200` when the key of a scripted hold names one
/// already made. Asked to wait until another item is done, it records that the item is blocked by
/// the other and answers `200` with `recorded: "dependency"`.
///
/// # Errors
/// `forbidden` for an integration, or for a `source_key` from a member who is not an admin;
/// `invalid_request` naming a missing or invalid field; `dependency_cycle`; `hold_already_met`
/// (`409`) for a hold until an item that already got as far as it asks; `not_found`.
pub async fn hold(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<HoldBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let Json(body) = body?;
    let input = HoldItemInput {
        item,
        wait: required("until", body.until)?.wait()?,
        text: parse_required("text", body.text.as_deref(), HoldText::parse)?,
        source_key: source_key(body.source_key.as_deref())?,
    };
    Ok(hold_reply(
        state.app.hold_item.execute(&actor, input).await?,
    ))
}

fn hold_reply(made: HoldMade) -> Response {
    match made {
        HoldMade::Held { hold, existing } => reply(
            if existing {
                StatusCode::OK
            } else {
                StatusCode::CREATED
            },
            &HoldAnswer::Hold {
                hold: HoldView::of(hold),
                existing,
            },
        ),
        HoldMade::Dependency(change) => reply(
            StatusCode::OK,
            &HoldAnswer::Dependency {
                dependency: Box::new(DependencyView::of(*change)),
            },
        ),
    }
}

/// Identifies a question turn on the item named in the route.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunQuestionHoldBody {
    run: String,
    turn: u32,
}

impl RunQuestionHoldBody {
    fn question(&self) -> Result<RunQuestionHold, ApiError> {
        RunQuestionHold::parse(&self.run, self.turn)
            .map_err(|error| ApiError::invalid_field("run_question", &error))
    }
}

/// Records the person hold for one run question turn, or answers its replay.
///
/// # Errors
/// An invalid turn or an item, role or store error.
pub async fn hold_run_question(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<RunQuestionHoldBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let Json(body) = body?;
    let made = state
        .app
        .hold_item
        .run_question(&actor, item, &body.question()?)
        .await?;
    Ok(hold_reply(made))
}

#[derive(Serialize)]
struct FoundQuestionHold {
    hold: Option<HoldId>,
}

/// Finds an active question hold without taking a page from the item view.
///
/// # Errors
/// An invalid turn or an item, role or store error.
pub async fn find_run_question_hold(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<RunQuestionHoldBody>, QueryRejection>,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let Query(query) = query?;
    let hold = state
        .app
        .hold_item
        .find_run_question(&actor, item, &query.question()?)
        .await?;
    Ok(reply(StatusCode::OK, &FoundQuestionHold { hold }))
}

/// The query of `DELETE /v1/items/{id}/holds/{hold}`.
#[derive(Deserialize)]
pub struct LiftQuery {
    reason: Option<String>,
}

#[derive(Serialize)]
struct LiftedAnswer {
    item: ItemId,
    hold: HoldId,
}

/// Lifts one of the item's holds, of any kind, for a reason.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a missing reason; `hold_not_found` for a
/// hold the item does not hold; `not_found`.
pub async fn lift(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<(String, String)>, PathRejection>,
    query: Result<Query<LiftQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let Path((item, hold)) = path?;
    let Query(query) = query?;
    let input = LiftHoldInput {
        item: item_in_path(&item)?,
        hold: hold_in_path(&hold)?,
        reason: reason(query.reason.as_deref())?,
    };
    let lifted = state.app.lift_hold.execute(&actor, input).await?;
    Ok(reply(
        StatusCode::OK,
        &LiftedAnswer {
            item: lifted.item,
            hold: lifted.hold,
        },
    ))
}

/// The body of `POST /v1/items/{id}/notes`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteBody {
    text: Option<String>,
    publish: Option<bool>,
    source_key: Option<String>,
    run_note: Option<RunNoteBody>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunNoteBody {
    run: String,
    turn: u32,
    kind: String,
}

#[derive(Serialize)]
struct NoteAnswer {
    note: MadeNoteView,
    existing: bool,
}

#[derive(Serialize)]
struct MadeNoteView {
    id: NoteId,
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    at: OffsetDateTime,
    text: String,
    published: bool,
}

/// Adds a note to the item: `201` with it, `200` when the key of a scripted note names one
/// already made. With `publish: true` the note is also meant for the item's issue in the tracker.
///
/// # Errors
/// `forbidden` for an integration, or for a `source_key` from a member who is not an admin;
/// `invalid_request` naming a missing or invalid field; `not_found`.
pub async fn note(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<NoteBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let Json(body) = body?;
    let input = AddNoteInput {
        item,
        text: parse_required("text", body.text.as_deref(), NoteText::parse)?,
        publish: body.publish.unwrap_or(false),
        source_key: source_key(body.source_key.as_deref())?,
    };
    let made = if let Some(id) = body.run_note {
        let kind = match id.kind.as_str() {
            "question" => RunNoteKind::Question,
            "answer" => RunNoteKind::Answer,
            _ => {
                return Err(ApiError::invalid_field(
                    "run_note.kind",
                    &"use question or answer",
                ));
            }
        };
        let turn = RunNote::parse(&id.run, id.turn, kind)
            .map_err(|error| ApiError::invalid_field("run_note", &error))?;
        let requested = input.text.clone();
        let made = state
            .app
            .add_note
            .execute_run_turn(&actor, input, &turn)
            .await?;
        if !turn.matches_text(requested.as_str(), made.note.text.as_str()) {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "run_note_changed",
                "This run turn already has a different note. Retry with the original text.",
            ));
        }
        made
    } else {
        state.app.add_note.execute(&actor, input).await?
    };
    let status = if made.existing {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok(reply(
        status,
        &NoteAnswer {
            note: MadeNoteView {
                id: made.note.id,
                at: made.note.at,
                text: made.note.text.as_str().to_owned(),
                published: made.note.publish,
            },
            existing: made.existing,
        },
    ))
}

/// The body of `POST /v1/items/{id}/stage`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageBody {
    stage: Option<String>,
    reason: Option<String>,
    only_from: Option<Vec<String>>,
}

#[derive(Serialize)]
struct StageAnswer {
    item: ItemId,
    from: Stage,
    to: Stage,
}

/// Moves a claimed item's work to `ready_for_qa` or back to `claimed`, for a reason. With
/// `only_from`, an item at any other stage is left where it is, and the answer says so: `from`
/// and `to` are the same.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` naming a missing or invalid field;
/// `invalid_stage_move` for a stage a member may not move the item to; `not_found`.
pub async fn stage(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<StageBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let Json(body) = body?;
    let input = SetStageInput {
        item,
        stage: parse_required("stage", body.stage.as_deref(), Stage::parse)?,
        only_from: body
            .only_from
            .map(|stages| {
                stages
                    .iter()
                    .enumerate()
                    .map(|(n, text)| parse(&format!("only_from[{n}]"), text, Stage::parse))
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?,
        reason: reason(body.reason.as_deref())?,
    };
    let set = state.app.set_stage.execute(&actor, input).await?;
    Ok(reply(
        StatusCode::OK,
        &StageAnswer {
            item: set.item,
            from: set.from,
            to: set.to,
        },
    ))
}

/// The body of `POST /v1/items/{id}/drop`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DropBody {
    reason: Option<String>,
}

#[derive(Serialize)]
struct DroppedAnswer {
    item: ItemId,
}

/// Drops an open item, for a reason: nobody will do it.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a missing reason;
/// `claimed_item_cannot_be_dropped` for an item somebody holds; `item_not_open` for a closed one;
/// `not_found`.
pub async fn drop(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<DropBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let Json(body) = body?;
    let input = DropItemInput {
        item,
        reason: parse_required("reason", body.reason.as_deref(), DropReason::parse)?,
    };
    let dropped = state.app.drop_item.execute(&actor, input).await?;
    Ok(reply(StatusCode::OK, &DroppedAnswer { item: dropped.item }))
}

#[derive(Serialize)]
struct PublishedAnswer {
    item: ItemView,
    issue: IssueView,
    /// `opened` when this request opened the issue, `existing` when the item had it, `pending`
    /// while another request opens it.
    outcome: &'static str,
}

/// Publishes the item in the project's tracker, whatever the project's rule for publishing says:
/// its issue is opened under the caller's own GitHub token before the answer. `200` with `issue`
/// (`{ref, number}`) and `outcome: "opened"`, or `outcome: "existing"` for an item that has its
/// issue; `202` with `issue: "pending"` while another request opens it. The request takes no body.
///
/// # Errors
/// `forbidden` for an integration; `not_found`; `not_publishable` (`409`) when the project writes
/// to no tracker, the item is done or dropped, or its reference names an issue elsewhere;
/// `tracker_token_missing` (`409`) when the caller has no usable GitHub token, or GitHub refused
/// it; `tracker_unavailable` (`503`) while the caller's token is paused (`details.until`), when the
/// issue could not be opened, or when the server is not connected to GitHub.
pub async fn publish(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let published = state.app.publish_item.execute(&actor, item).await?;
    let (status, outcome) = match published.outcome {
        PublishOutcome::Opened => (StatusCode::OK, "opened"),
        PublishOutcome::Existing => (StatusCode::OK, "existing"),
        PublishOutcome::Pending => (StatusCode::ACCEPTED, "pending"),
    };
    let answer = PublishedAnswer {
        item: ItemView::of(published.item),
        issue: IssueView::of(&published.issue),
        outcome,
    };
    Ok(reply(status, &answer))
}

/// The body of `POST /v1/items/{id}/evidence`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceBody {
    evidence: Option<String>,
}

#[derive(Serialize)]
struct EvidenceAnswer {
    item: ItemId,
    /// Whether this evidence was new to the item.
    recorded: bool,
}

/// Gives evidence to a completed item: `recorded: false` when the item holds the same evidence
/// already.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for missing or invalid evidence;
/// `evidence_not_accepted` for an item that is not done; `not_found`.
pub async fn evidence(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<EvidenceBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let Json(body) = body?;
    let input = GiveEvidenceInput {
        item,
        evidence: parse_required("evidence", body.evidence.as_deref(), Evidence::parse)?,
    };
    let taken = state.app.give_evidence.execute(&actor, input).await?;
    Ok(reply(
        StatusCode::OK,
        &EvidenceAnswer {
            item,
            recorded: taken.recorded,
        },
    ))
}

/// The body of `POST /v1/items/{id}/links`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkBody {
    to: Option<u64>,
    kind: Option<String>,
}

#[derive(Serialize)]
struct LinkAnswer {
    link: LinkView,
    /// The item a `same` link dropped, the newer of the two, when it dropped one.
    dropped: Option<ItemId>,
    existing: bool,
}

/// Links the item to another: `201` with the link, `200` when the two were linked so already. A
/// `same` link drops the newer of the two when it is open.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` naming a missing or invalid field;
/// `link_to_itself`; `not_found`.
pub async fn link(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<LinkBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let from = path_item(path)?;
    let Json(body) = body?;
    let input = LinkItemsInput {
        from,
        to: item_in_body("to", body.to)?,
        kind: parse_required("kind", body.kind.as_deref(), LinkKind::parse)?,
    };
    let made = state.app.link_items.execute(&actor, input).await?;
    let status = if made.existing {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok(reply(
        status,
        &LinkAnswer {
            link: LinkView::of(made.link),
            dropped: made.dropped,
            existing: made.existing,
        },
    ))
}

/// The query of `DELETE /v1/items/{id}/links`: the link, and why it is taken back.
#[derive(Deserialize)]
pub struct UnlinkQuery {
    to: Option<String>,
    kind: Option<String>,
    reason: Option<String>,
}

#[derive(Serialize)]
struct UnlinkedAnswer {
    /// Whether there was such a link to take back.
    removed: bool,
}

/// Takes back how the item relates to `to`, whichever of the two the link was recorded on:
/// `200` with `removed: false` when they are not linked so.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` naming a missing or invalid field;
/// `link_stays` (`409`) for a `same` link; `not_found`.
pub async fn unlink(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<UnlinkQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let Query(query) = query?;
    let input = UnlinkItemsInput {
        item,
        other: ItemId(parse_required("to", query.to.as_deref(), record_id_text)?),
        kind: parse_required("kind", query.kind.as_deref(), LinkKind::parse)?,
        reason: reason(query.reason.as_deref())?,
    };
    let removed = state.app.unlink_items.execute(&actor, input).await?;
    Ok(reply(StatusCode::OK, &UnlinkedAnswer { removed }))
}

/// The query of `GET /v1/items/{id}/history`.
#[derive(Deserialize)]
pub struct HistoryQuery {
    limit: Option<String>,
    cursor: Option<String>,
}

/// The item's history, newest first, page by page: `limit` events (20 unless asked, at most 100)
/// before `cursor`, and the cursor of the page of older events. A page never holds more than 16
/// KiB; one that would holds fewer events and says `shrunk: true`. What an older `yw` client cannot
/// read is [left out](ClientReads::event) of the page it is served.
///
/// # Errors
/// `invalid_request` naming `limit` or `cursor`; `not_found`.
pub async fn history(
    State(state): State<AppState>,
    Authed(actor): Authed,
    reads: ClientReads,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<HistoryQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let item = path_item(path)?;
    let Query(query) = query?;
    let page = asked(
        query.limit.as_deref(),
        query.cursor.as_deref(),
        HistoryCursor::parse,
    )?;
    let history = &state.app.item_history;
    let actor = &actor;
    let answer = fitted(page, LIST_ANSWER_LIMIT, move |page| async move {
        history
            .execute(actor, item, page)
            .await
            .map(|page| HistoryPageView::of(page, reads))
    })
    .await?;
    Ok(reply(StatusCode::OK, &answer))
}

fn path_item(path: Result<Path<String>, PathRejection>) -> Result<ItemId, ApiError> {
    let Path(id) = path?;
    item_in_path(&id)
}
