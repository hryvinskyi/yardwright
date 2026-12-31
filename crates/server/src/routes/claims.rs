//! `POST /v1/items/{id}/claim`, `/claim/narrow`, `/claim/take-on`, `/claim/pass-back`, `/takeover`,
//! `/release` and `/done`: taking, narrowing, passing to a run and back, taking over and ending a
//! claim on a work item.

use std::collections::{BTreeMap, BTreeSet};

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;

use yw_app::named::{EndedClaim, NamedClaim};
use yw_app::use_cases::{
    Announced, ClaimItemInput, CompleteInput, NarrowClaimInput, PassBackInput, PassedClaim,
    PendingNote, SimilarClosed, TakeOnInput, TakeOverInput, WideInput, WideNote,
};
use yw_domain::area::QualifiedArea;
use yw_domain::claim::{ClaimOutcome, TakeOn};
use yw_domain::grant::GrantDecision;
use yw_domain::handle::Handle;
use yw_domain::handover::ClaimKind;
use yw_domain::ids::{ItemId, MessageId, SessionId, ThreadId};
use yw_domain::item::Evidence;
use yw_domain::message::Body;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::RunKey;
use yw_domain::wide::WideReason;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{
    item_in_path, parse, parse_required, parse_unless_blank, required, session_in_body,
};
use crate::http::AppState;
use crate::views::items::PullRequestView;
use crate::views::tracker::IssueView;
use crate::views::{ClaimView, ItemNameView, reply};

/// The body of `POST /v1/items/{id}/claim`.
#[derive(Deserialize)]
pub struct ClaimBody {
    session_id: Option<u64>,
    areas: Option<Vec<String>>,
    wide: Option<WideBody>,
    kind: Option<String>,
    branches: Option<Value>,
}

impl ClaimBody {
    /// The claim on `item` as the use case takes it.
    fn input(self, item: ItemId) -> Result<ClaimItemInput, ApiError> {
        Ok(ClaimItemInput {
            item,
            session: session_in_body("session_id", self.session_id)?,
            areas: self.areas.unwrap_or_default(),
            wide: self.wide.map(WideBody::input).transpose()?,
            kind: kind_in_body(self.kind.as_deref())?,
            branches: branches_in_body(self.branches)?,
        })
    }
}

/// A claim request that carries a managed run's key.
#[derive(Deserialize)]
pub struct RunClaimBody {
    #[serde(flatten)]
    claim: ClaimBody,
    run: String,
}

/// The `wide` object of a claim's body.
#[derive(Deserialize)]
pub struct WideBody {
    areas: Option<Vec<String>>,
    reason: Option<String>,
}

impl WideBody {
    /// The scope as the use case takes it.
    fn input(self) -> Result<WideInput, ApiError> {
        Ok(WideInput {
            areas: required("wide.areas", self.areas)?,
            reason: parse_required("wide.reason", self.reason.as_deref(), WideReason::parse)?,
        })
    }
}

/// An announcement a wide claim sent.
#[derive(Serialize)]
struct AnnouncedView {
    /// The holder asked.
    to: Handle,
    /// The areas of theirs it asks about.
    areas: BTreeSet<QualifiedArea>,
    /// Its message, which the holder acknowledges.
    message_id: MessageId,
    /// Its thread.
    thread_id: ThreadId,
    /// Why yw acknowledged it on the holder's behalf as it was sent (`untouched`, `idle`,
    /// `in_review`, `waited`); `null` while it waits for the holder.
    acked_by_dibs: Option<GrantDecision>,
}

impl AnnouncedView {
    fn of(announced: Announced) -> Self {
        Self {
            to: announced.to,
            areas: announced.ask.areas,
            message_id: announced.ask.message,
            thread_id: announced.thread,
            acked_by_dibs: announced.ask.acked_by_dibs,
        }
    }
}

/// An area the claim holds that another member's live wide claim names.
#[derive(Serialize)]
struct InsideWideView {
    area: QualifiedArea,
    /// The wide claim's member.
    holder: Handle,
    /// The wide claim's item.
    item: ItemNameView,
    /// The announcement that asks the caller about the area, when one waits for them.
    message_id: Option<MessageId>,
}

impl InsideWideView {
    fn of(note: WideNote) -> Self {
        Self {
            area: note.area,
            holder: note.holder,
            item: ItemNameView::of(note.item),
            message_id: note.message,
        }
    }
}

#[derive(Serialize)]
struct ClaimAnswer {
    /// `new` for a first claim, `renewed` when the caller already held the item.
    outcome: &'static str,
    claim: ClaimView,
    /// Areas a renewal no longer holds: another member holds them now, or the settings dropped
    /// them.
    dropped_areas: BTreeSet<QualifiedArea>,
    /// The items the claimed item waits for that are neither done nor closed: the claim is made,
    /// and the caller is warned.
    blocked_by: Vec<ItemNameView>,
    /// The item claimed.
    item: ItemNameView,
    /// For a wide claim, the announcements it sent to the holders of its areas.
    announced: Vec<AnnouncedView>,
    /// The areas the claim holds that other members' live wide claims name.
    inside_wide: Vec<InsideWideView>,
    /// The areas the claim waits for another member's debt claim to hand over.
    pending: Vec<PendingNoteView>,
    /// Up to five done or dropped items similar to the one claimed, most similar first.
    similar_closed: Vec<SimilarClosedView>,
    /// The issue the claim published the item in, or `pending` while its opening is under way;
    /// left out when the claim publishes nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    issue: Option<IssueView>,
}

/// A closed item similar to the claimed one.
#[derive(Serialize)]
struct SimilarClosedView {
    item: ItemNameView,
    /// The pull requests its work was reported in.
    pull_requests: Vec<PullRequestView>,
}

impl SimilarClosedView {
    fn of(similar: SimilarClosed) -> Self {
        Self {
            item: ItemNameView::of(similar.item),
            pull_requests: similar
                .pull_requests
                .into_iter()
                .map(PullRequestView::of)
                .collect(),
        }
    }
}

/// An area the claim waits for.
#[derive(Serialize)]
struct PendingNoteView {
    area: QualifiedArea,
    /// The debt claim's holder.
    holder: Handle,
    /// The debt claim's item.
    item: ItemNameView,
    /// Whether the holder was asked to hand it over; not while their claim is in review.
    asked: bool,
}

impl PendingNoteView {
    fn of(note: PendingNote) -> Self {
        Self {
            area: note.area,
            holder: note.holder,
            item: ItemNameView::of(note.item),
            asked: note.asked,
        }
    }
}

/// Claims the item for the caller, or renews the caller's own claim. `areas` are named as a person
/// names them: `repo:area`, or a bare name exactly one repository declares. A blocked item is
/// claimed all the same; `blocked_by` names what it waits for. With `wide: {areas, reason}` the
/// claim is wide: it holds none of those areas, and each holder of one is sent an announcement to
/// acknowledge, which `announced` lists, with `acked_by_dibs` naming why yw acknowledged one on
/// its holder's behalf at once; a renewal adds to the scope it had. `kind` is `feature`
/// (the default) or `debt`, for a new claim; a renewal keeps the kind it has. A feature claim over
/// an area other members hold only under debt claims waits for it, which `pending` lists; a
/// renewal naming another kind than the claim has is refused. `branches`, an object from a
/// repository (its id, `api`, or its remote's path, `acme/api`) to a branch name, names the branch
/// the claim's work is on there: it replaces a branch learned from a checkout or named before, and
/// waits while a pull request's head or a pool worktree's branch the claim recorded still holds.
/// `similar_closed` names up to five done or dropped items similar to the one claimed, with their
/// pull requests: earlier work to read before starting.
///
/// In a project that writes to a tracker, a claim of an item its rule publishes at a claim opens
/// the item's issue first, under the caller's own GitHub token: `issue` names it
/// (`{ref, number}`) and `item.ref` is that issue; `issue` is `pending` while another request
/// opens it. A claim refused after the issue was opened answers its refusal with `details.issue`.
///
/// # Errors
/// `held`, `stale`, `area_held` or `wide_overlap` (`409`, naming the member in the way; an area
/// another claim waits for is `area_held` with `waiting`); `kind_fixed` (`409`);
/// `wide_and_held`, `invalid_wide`, `item_closed`, `unknown_area`, `invalid_area`,
/// `ambiguous_area`, `unlisted_repository` (naming the repository of `branches` as given),
/// `not_found`, `forbidden` for an integration; `invalid_request` for a malformed body, a
/// malformed branch or two names of one repository with two branches (naming `branches`);
/// `tracker_token_missing` (`409`) when the item is published and the caller has no usable
/// GitHub token, or GitHub refused it; `tracker_unavailable` (`503`) when the caller's token is
/// paused (`details.until`) or the issue could not be opened.
pub async fn claim(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<ClaimBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(id) = path?;
    let item = item_in_path(&id)?;
    claim_item(&state, &actor, body?.0.input(item)?, None).await
}

/// Claims work under the session and worktree hold of a managed run.
/// # Errors
/// The ordinary claim errors and a conflict if the session, hold or existing claim do not match.
pub async fn claim_for_run(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<RunClaimBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(id) = path?;
    let item = item_in_path(&id)?;
    let Json(body) = body?;
    claim_item(&state, &actor, body.claim.input(item)?, Some(&body.run)).await
}

/// Makes the claim, as the managed run `run` when one is named, and answers what it made.
///
/// # Errors
/// The answer for the use case's refusal or failure.
pub(crate) async fn claim_item(
    state: &AppState,
    actor: &yw_app::Actor,
    input: ClaimItemInput,
    run: Option<&str>,
) -> Result<Response, ApiError> {
    let made = if let Some(run) = run {
        state
            .app
            .claim_item
            .execute_for_run(actor, input, run)
            .await?
    } else {
        state.app.claim_item.execute(actor, input).await?
    };
    let (name, claim, dropped_areas) = match made.outcome {
        ClaimOutcome::New { claim } => ("new", claim, BTreeSet::new()),
        ClaimOutcome::Renewed {
            claim,
            dropped_areas,
        } => ("renewed", claim, dropped_areas),
    };
    let answer = ClaimAnswer {
        outcome: name,
        claim: ClaimView::of(NamedClaim {
            claim,
            holder: made.holder,
        }),
        dropped_areas,
        blocked_by: made.blocked_by.into_iter().map(ItemNameView::of).collect(),
        item: ItemNameView::of(made.item),
        announced: made.announced.into_iter().map(AnnouncedView::of).collect(),
        inside_wide: made
            .inside_wide
            .into_iter()
            .map(InsideWideView::of)
            .collect(),
        pending: made.pending.into_iter().map(PendingNoteView::of).collect(),
        similar_closed: made
            .similar_closed
            .into_iter()
            .map(SimilarClosedView::of)
            .collect(),
        issue: made.issue.as_ref().map(IssueView::of),
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// The branches a claim's body names: an object from a repository, as the person names it, to a
/// branch name, each branch name checked. The repositories are resolved by the use case.
fn branches_in_body(branches: Option<Value>) -> Result<BTreeMap<String, BranchName>, ApiError> {
    let entries = match branches {
        None | Some(Value::Null) => return Ok(BTreeMap::new()),
        Some(Value::Object(entries)) => entries,
        Some(_) => return Err(ApiError::invalid_field("branches", &NOT_BRANCHES)),
    };
    entries
        .into_iter()
        .map(|(repo, branch)| match branch {
            Value::String(text) => Ok((repo, parse("branches", &text, BranchName::parse)?)),
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::Array(_)
            | Value::Object(_) => Err(ApiError::invalid_field("branches", &NOT_BRANCHES)),
        })
        .collect()
}

/// What `branches` must be.
const NOT_BRANCHES: &str = "it is an object from a repository to the name of a branch";

/// The body of `POST /v1/items/{id}/claim/narrow`.
#[derive(Deserialize)]
pub struct NarrowBody {
    areas: Option<Vec<String>>,
}

/// An area a narrowing handed over.
#[derive(Serialize)]
struct HandedOverView {
    area: QualifiedArea,
    /// The item of the claim that holds it now.
    to: ItemNameView,
    /// That claim's holder.
    holder: Handle,
}

#[derive(Serialize)]
struct NarrowAnswer {
    /// The claim as it stands now.
    claim: ClaimView,
    /// The item.
    item: ItemNameView,
    /// The areas it gave up.
    areas: BTreeSet<QualifiedArea>,
    /// The areas given up that another claim waited for, each with where it went.
    handed_over: Vec<HandedOverView>,
}

/// Gives `areas` of the caller's claim up, live or stale: the claim neither holds nor waits for
/// them any more, and an area another claim waited for is handed over to it in the same
/// transaction. An area the claim neither holds nor waits for changes nothing, so a repeat answers
/// the same claim and gives nothing up.
///
/// # Errors
/// `forbidden` for an integration; `not_holder` (`403`, naming the holder), `no_claim` (`409`),
/// `unknown_area`, `invalid_area`, `ambiguous_area`, `not_found`; `invalid_request` for a missing
/// `areas`.
pub async fn narrow(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<NarrowBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let item = path_item(path)?;
    let Json(body) = body?;
    let input = NarrowClaimInput {
        item,
        areas: required("areas", body.areas)?,
    };
    let narrowed = state.app.narrow_claim.execute(&actor, input).await?;
    let answer = NarrowAnswer {
        claim: ClaimView::of(narrowed.claim),
        item: ItemNameView::of(narrowed.item),
        areas: narrowed.areas,
        handed_over: narrowed
            .handed_over
            .into_iter()
            .map(|handed| HandedOverView {
                area: handed.area,
                to: ItemNameView::of(handed.to),
                holder: handed.holder,
            })
            .collect(),
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// The body of `POST /v1/items/{id}/takeover`.
#[derive(Deserialize)]
pub struct TakeOverBody {
    session_id: Option<u64>,
    reason: Option<String>,
    areas: Option<Vec<String>>,
    kind: Option<String>,
}

#[derive(Serialize)]
struct TakeOverAnswer {
    claim: ClaimView,
    previous_holder: Handle,
    dropped_areas: BTreeSet<QualifiedArea>,
    /// The thread that told the previous holder the reason.
    thread_id: ThreadId,
    /// The item taken over.
    item: ItemNameView,
    /// The announcements the carried-on wide scope sent, in the caller's name.
    announced: Vec<AnnouncedView>,
}

/// The `kind` of a body, when it names one.
fn kind_in_body(text: Option<&str>) -> Result<Option<ClaimKind>, ApiError> {
    text.map(|text| parse("kind", text, ClaimKind::parse))
        .transpose()
}

/// Takes over another member's stale claim; the previous holder is sent `reason` in a thread about
/// the item. `reason` is optional: absent, empty or only whitespace, yw writes the standing
/// reason instead, which says how long the claim showed no sign of work. `kind` names the new
/// claim's kind; without it, the previous claim's kind carries on.
///
/// # Errors
/// `not_stale` (naming the holder), `own_claim`, `nothing_to_take`, `area_held` (`409`);
/// `item_closed`, area refusals, `not_found`, `forbidden` for an integration; `invalid_request`
/// for a reason longer than a message holds or with a NUL.
pub async fn take_over(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<TakeOverBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(id) = path?;
    let item = item_in_path(&id)?;
    let Json(body) = body?;
    let input = TakeOverInput {
        item,
        session: session_in_body("session_id", body.session_id)?,
        areas: body.areas.unwrap_or_default(),
        reason: parse_unless_blank("reason", body.reason.as_deref(), Body::parse)?,
        kind: kind_in_body(body.kind.as_deref())?,
    };
    let taken = state.app.take_over.execute(&actor, input).await?;
    let answer = TakeOverAnswer {
        previous_holder: taken.previous_holder,
        claim: ClaimView::of(NamedClaim {
            claim: taken.takeover.claim,
            holder: taken.holder,
        }),
        dropped_areas: taken.takeover.dropped_areas,
        thread_id: taken.thread,
        item: ItemNameView::of(taken.item),
        announced: taken.announced.into_iter().map(AnnouncedView::of).collect(),
    };
    Ok(reply(StatusCode::OK, &answer))
}

#[derive(Serialize)]
struct EndedAnswer {
    /// The claim that ended.
    claim: ClaimView,
    /// The item it was on.
    item: ItemNameView,
}

/// Releases the caller's claim, live or stale; the item is open again.
///
/// # Errors
/// `forbidden` for an integration;
/// `not_holder` (`403`, naming the holder), `no_claim` (`409`), `not_found`.
pub async fn release(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let item = path_item(path)?;
    let ended = state.app.release.execute(&actor, item).await?;
    Ok(answer_ended(ended))
}

/// Identity expected by a caller that owns a working claim.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnedReleaseBody {
    session_id: SessionId,
    #[serde(default, with = "time::serde::rfc3339::option")]
    claimed_at: Option<OffsetDateTime>,
}

/// Releases a working claim only if its ownership still matches.
///
/// # Errors
/// `no_claim` when the expected claim no longer exists, or a validation or storage error.
pub async fn release_owned(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<OwnedReleaseBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(expected) = body?;
    let item = path_item(path)?;
    let release = &state.app.release;
    let ended = match expected.claimed_at {
        Some(at) => {
            release
                .execute_owned(&actor, item, expected.session_id, at)
                .await?
        }
        None => {
            release
                .execute_acquired(&actor, item, expected.session_id)
                .await?
        }
    };
    Ok(answer_ended(ended))
}

/// The body of `POST /v1/items/{id}/claim/take-on`: the run and the claim as its member saw it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TakeOnBody {
    session_id: SessionId,
    run: RunKey,
    in_pool: bool,
    #[serde(with = "time::serde::rfc3339")]
    claimed_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    renewed_at: OffsetDateTime,
    pr: PrRef,
}

/// Passes the caller's claim, in review, to a run of theirs that goes on in its pull request.
/// Sending it again changes nothing.
///
/// # Errors
/// `forbidden` for an integration; `not_holder` (`403`, naming the holder); `not_found`; and with
/// `409`: `no_claim`, `run_session_mismatch`, `run_worktree_required`, `run_claim_conflict` when a
/// run owns the claim, `pr_not_recorded`, `run_claim_changed` when it was renewed or made anew
/// since, `run_at_work` when another run of the caller works on the item or in that pull request,
/// `run_waits_there` when one waits with the pull request.
pub async fn take_on(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<TakeOnBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Json(body) = body?;
    let input = TakeOnInput {
        item: path_item(path)?,
        run: body.run,
        session: body.session_id,
        in_pool: body.in_pool,
        seen: TakeOn {
            claimed_at: body.claimed_at,
            renewed_at: body.renewed_at,
            pull: body.pr,
        },
    };
    let passed = state.app.claim_passing.take_on(&actor, input).await?;
    Ok(answer_passed(passed))
}

/// The body of `POST /v1/items/{id}/claim/pass-back`: the run and when the claim it took on began.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PassBackBody {
    run: RunKey,
    #[serde(with = "time::serde::rfc3339")]
    claimed_at: OffsetDateTime,
}

/// Gives the claim a run took on back to the caller. A claim that run owns no more stays as it is.
///
/// # Errors
/// `forbidden` for an integration; `not_holder` (`403`, naming the holder); `no_claim` (`409`) when
/// that claim is no longer held; `not_found`.
pub async fn pass_back(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<PassBackBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Json(body) = body?;
    let input = PassBackInput {
        item: path_item(path)?,
        run: body.run,
        claimed_at: body.claimed_at,
    };
    let passed = state.app.claim_passing.pass_back(&actor, input).await?;
    Ok(answer_passed(passed))
}

#[derive(Serialize)]
struct PassedAnswer {
    /// The claim as it stands now.
    claim: ClaimView,
    /// The item it is on.
    item: ItemNameView,
}

fn answer_passed(passed: PassedClaim) -> Response {
    let answer = PassedAnswer {
        claim: ClaimView::of(passed.claim),
        item: ItemNameView::of(passed.item),
    };
    reply(StatusCode::OK, &answer)
}

/// The body of `POST /v1/items/{id}/done`, which may be left out. `session_id`, which callers
/// send with every claim action, is accepted and ignored: a completion ends the claim whichever
/// session sends it. Any other field is refused.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoneBody {
    evidence: Option<String>,
    #[serde(rename = "session_id")]
    _session: Option<IgnoredAny>,
}

/// Completes the caller's claim; the item is done. Evidence given with it is kept on the item.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for invalid evidence;
/// `not_holder` (`403`, naming the holder), `no_claim` (`409`), `not_found`.
pub async fn done(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Option<Json<DoneBody>>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let item = path_item(path)?;
    let evidence = body?
        .and_then(|Json(body)| body.evidence)
        .map(|text| parse("evidence", &text, Evidence::parse))
        .transpose()?;
    let ended = state
        .app
        .complete
        .execute(&actor, CompleteInput { item, evidence })
        .await?;
    Ok(answer_ended(ended))
}

fn path_item(path: Result<Path<String>, PathRejection>) -> Result<ItemId, ApiError> {
    let Path(id) = path?;
    item_in_path(&id)
}

fn answer_ended(ended: EndedClaim) -> Response {
    let answer = EndedAnswer {
        claim: ClaimView::of(ended.claim),
        item: ItemNameView::of(ended.item),
    };
    reply(StatusCode::OK, &answer)
}
