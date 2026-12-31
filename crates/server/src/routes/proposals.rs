//! The proposals of candidates: `GET` and `POST /v1/proposals`, `GET /v1/proposals/live`,
//! `GET /v1/candidates/{start}/proposal`, the decisions under `/v1/proposals/{id}`, and the steps of a publication under
//! `/v1/proposals/{id}/publication`. Every route refuses an integration before it reads the request.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use yw_app::ports::ProposalsListed;
use yw_app::use_cases::{DecidedProposal, Leads};
use yw_domain::ids::ProposalId;
use yw_domain::proposal::{
    CandidateStart, Decided, DoneOutside, Hand, ProposalWords, ProposedCandidate, PublicationFact,
    WayDigest, Withdrawal,
};
use yw_domain::recipient::RecipientName;
use yw_domain::session::HostName;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{
    parse, parse_required, parse_unless_blank, proposal_in_path, required, shaped,
};
use crate::http::AppState;
use crate::views::proposals::{DecidedView, ListedView, ProposalView, ShownView};
use crate::views::{Done, reply};

/// The query of `GET /v1/proposals`.
#[derive(Deserialize)]
pub struct ListQuery {
    all: Option<bool>,
}

#[derive(Serialize)]
struct ListAnswer {
    /// The newest first, at most 200.
    proposals: Vec<ListedView>,
}

/// Lists the project's open proposals, newest first; with `all`, the closed ones too.
///
/// # Errors
/// `forbidden` for an integration; `invalid_query` for a malformed query string.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(query) = query?;
    let listed = if query.all.unwrap_or_default() {
        ProposalsListed::All
    } else {
        ProposalsListed::Open
    };
    let proposals = state.app.proposals.list(&actor, listed).await?;
    let now = state.clock.now();
    let proposals = proposals.into_iter();
    let answer = ListAnswer {
        proposals: proposals.map(|one| ListedView::of(one, now)).collect(),
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// The query of `GET /v1/proposals/live`.
#[derive(Deserialize)]
pub struct LiveQuery {
    recipient: Option<String>,
}

#[derive(Serialize)]
struct LiveAnswer {
    /// What was proposed of the version; `null` when yw knows of none that worked there.
    proposed: Option<ProposedCandidate>,
}

/// Answers the last version that worked at a recipient, as it was proposed.
///
/// # Errors
/// `forbidden` for an integration; `invalid_query` for a malformed query string; `invalid_request` without a
/// `recipient`, and for a text that is no name of one.
pub async fn live(
    State(state): State<AppState>,
    Authed(actor): Authed,
    query: Result<Query<LiveQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Query(query) = query?;
    let recipient = parse_required(
        "recipient",
        query.recipient.as_deref(),
        RecipientName::parse,
    )?;
    let proposed = state.app.proposals.last_live(&actor, &recipient).await?;
    Ok(reply(StatusCode::OK, &LiveAnswer { proposed }))
}

/// The body of `POST /v1/proposals`.
#[derive(Deserialize)]
pub struct ProposeBody {
    proposed: Option<Value>,
}

/// Proposes a candidate and answers `201` with the proposal; `200` with the open one when the candidate is
/// proposed already in the same way.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a `proposed` that is missing or breaks a rule;
/// `proposal_incomplete`, `proposal_too_large`; `unknown_recipient` when the project's settings name
/// recipients and not this one; `proposal_differs` (`409`) when the candidate is proposed with something
/// else about it.
pub async fn propose(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<ProposeBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Json(body) = body?;
    let rule = "what is proposed is a candidate that was checked, with its changes, each at a full commit, \
                and the way it is published";
    let proposed: ProposedCandidate =
        shaped("proposed", required("proposed", body.proposed)?, rule)?;
    let made = state.app.proposals.propose(&actor, proposed).await?;
    let status = match made.decided {
        Decided::Now => StatusCode::CREATED,
        Decided::Before => StatusCode::OK,
    };
    Ok(decided(&state, status, made))
}

fn decided(state: &AppState, status: StatusCode, answer: DecidedProposal) -> Response {
    reply(status, &DecidedView::of(answer, state.clock.now()))
}

/// The proposal of the candidate whose id begins with `start`: the open one, or else the newest.
///
/// # Errors
/// `forbidden` for an integration; `not_found` when no such candidate was proposed;
/// `ambiguous_candidate` (`422`) when several were.
pub async fn find(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(text) = path?;
    let start = parse("start", &text, CandidateStart::parse)?;
    let shown = state.app.proposals.find(&actor, &start).await?;
    let answer = ShownView::of(shown, state.clock.now());
    Ok(reply(StatusCode::OK, &answer))
}

/// Approves a proposal and answers it. One with an approval that still counts stays as it is, whoever gave that.
///
/// # Errors
/// `forbidden` for an integration; `not_found`; `unknown_recipient`; `not_an_approver`, `own_proposal`
/// (`403`); `recipient_moved`, `proposal_closed` (`409`).
pub async fn approve(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let id = proposal_of(path)?;
    let answer = state.app.proposals.approve(&actor, id).await?;
    Ok(decided(&state, StatusCode::OK, answer))
}

fn proposal_of(path: Result<Path<String>, PathRejection>) -> Result<ProposalId, ApiError> {
    let Path(text) = path?;
    proposal_in_path(&text)
}

/// The body of `POST /v1/proposals/{id}/decline`.
#[derive(Deserialize)]
pub struct DeclineBody {
    why: Option<String>,
}

/// Declines a proposal, which closes it.
///
/// # Errors
/// `forbidden` for an integration; `not_found`; `invalid_request` without a `why`; `not_an_approver`
/// (`403`); `proposal_approved`, `proposal_closed` (`409`).
pub async fn decline(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<DeclineBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let id = proposal_of(path)?;
    let Json(body) = body?;
    let why = parse_required("why", body.why.as_deref(), ProposalWords::parse)?;
    let answer = state.app.proposals.decline(&actor, id, why).await?;
    Ok(decided(&state, StatusCode::OK, answer))
}

/// The body of `POST /v1/proposals/{id}/withdraw`.
#[derive(Deserialize)]
pub struct WithdrawBody {
    why: Option<String>,
    /// The `outside` of the proposal as it was read last.
    outside: Option<Value>,
}

/// Takes a proposal back, which closes it. When its publication began, it closes as one whose end is not
/// known.
///
/// # Errors
/// `forbidden` for an integration; `not_found`; `invalid_request` for an invalid `why` or `outside`;
/// `not_to_withdraw` (`403`); `withdrawal_needs_words` (`422`); `publication_runs`,
/// `publication_still_asked`, `publication_began` when its publication began and `outside` does not say so,
/// `publication_went_on` when that is something else now, `proposal_closed` (`409`).
pub async fn withdraw(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<WithdrawBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let id = proposal_of(path)?;
    let Json(body) = body?;
    let why = parse_unless_blank("why", body.why.as_deref(), ProposalWords::parse)?;
    let rule = "outside is that of the proposal as it was read last";
    let outside: Option<DoneOutside> =
        (body.outside.map(|outside| shaped("outside", outside, rule))).transpose()?;
    let withdrawal = Withdrawal { why, outside };
    let answer = (state.app.proposals)
        .withdraw(&actor, id, withdrawal)
        .await?;
    Ok(decided(&state, StatusCode::OK, answer))
}

/// The body of `POST /v1/proposals/{id}/publication/begin`.
#[derive(Deserialize)]
pub struct BeginBody {
    hand: Option<String>,
    way: Option<String>,
    host: Option<String>,
}

fn leads(hand: Option<&str>, way: Option<&str>) -> Result<Leads, ApiError> {
    Ok(Leads {
        hand: hand_of(hand)?,
        way: parse_required("way", way, WayDigest::parse)?,
    })
}

fn hand_of(text: Option<&str>) -> Result<Hand, ApiError> {
    parse_required("hand", text, Hand::parse)
}

/// Lets the process that calls itself `hand`, on `host`, lead the publication, and answers how far that is:
/// `unasked`, `asked` with the seconds for which a program may still work, or `taken`.
///
/// # Errors
/// `forbidden` for an integration; `not_found`; `invalid_request` for a missing or invalid field;
/// `unknown_recipient`; `not_a_publisher` (`403`); `not_approved`, `approval_lapsed`,
/// `another_way_to_publish`, `publication_runs`, `recipient_moved`, `proposal_closed` (`409`).
pub async fn begin(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<BeginBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let id = proposal_of(path)?;
    let Json(body) = body?;
    let leads = leads(body.hand.as_deref(), body.way.as_deref())?;
    let host = parse_required("host", body.host.as_deref(), HostName::parse_seen)?;
    let proposals = &state.app.proposals;
    let standing = proposals.begin(&actor, id, &leads, host).await?;
    Ok(reply(StatusCode::OK, &standing))
}

/// The body of `POST /v1/proposals/{id}/publication/beat` and `…/let-go`.
#[derive(Deserialize)]
pub struct HandBody {
    hand: Option<String>,
}

/// Hears that the process still works, and answers how far the publication is, as `begin` does.
///
/// # Errors
/// `forbidden` for an integration; `not_found`; `invalid_request` for a missing or invalid `hand`;
/// `publication_led_elsewhere`, `proposal_closed` (`409`).
pub async fn beat(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<HandBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let id = proposal_of(path)?;
    let Json(body) = body?;
    let hand = hand_of(body.hand.as_deref())?;
    let standing = state.app.proposals.sign(&actor, id, &hand).await?;
    Ok(reply(StatusCode::OK, &standing))
}

/// The body of `POST /v1/proposals/{id}/publication/ask`.
#[derive(Deserialize)]
pub struct AskBody {
    hand: Option<String>,
    way: Option<String>,
}

/// Lets the process call the program once, and answers `allowed`; `not_yet` with the seconds for which a
/// program that was called before may still work.
///
/// # Errors
/// As those of `begin`, and `publication_led_elsewhere`, `publication_taken` (`409`).
pub async fn ask(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<AskBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let id = proposal_of(path)?;
    let Json(body) = body?;
    let leads = leads(body.hand.as_deref(), body.way.as_deref())?;
    let asking = state.app.proposals.ask(&actor, id, &leads).await?;
    Ok(reply(StatusCode::OK, &asking))
}

/// The body of `POST /v1/proposals/{id}/publication/record`.
#[derive(Deserialize)]
pub struct RecordBody {
    hand: Option<String>,
    fact: Option<Value>,
}

#[derive(Serialize)]
struct RecordedAnswer {
    proposal: ProposalView,
}

/// Records what the process found out, and answers the proposal as it is then.
///
/// # Errors
/// `forbidden` for an integration; `not_found`; `invalid_request` for a missing or invalid field;
/// `publication_led_elsewhere`, `publication_still_asked`, `publication_taken`, `proposal_closed` (`409`).
pub async fn record(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<RecordBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let id = proposal_of(path)?;
    let Json(body) = body?;
    let hand = hand_of(body.hand.as_deref())?;
    let rule = "what is found out has a kind, and the words or the version that go with it";
    let fact: PublicationFact = shaped("fact", required("fact", body.fact)?, rule)?;
    let proposal = state.app.proposals.record(&actor, id, &hand, fact).await?;
    let answer = RecordedAnswer {
        proposal: ProposalView::of(proposal, state.clock.now()),
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// Lets the process go that ends by itself, so that another one need not wait. One that does not lead
/// changes nothing.
///
/// # Errors
/// `forbidden` for an integration; `not_found`; `invalid_request` for a missing or invalid `hand`.
pub async fn let_go(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<HandBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let id = proposal_of(path)?;
    let Json(body) = body?;
    let hand = hand_of(body.hand.as_deref())?;
    state.app.proposals.let_go(&actor, id, &hand).await?;
    Ok(reply(StatusCode::OK, &Done {}))
}
