//! The typed HTTP client of the yw API: one method per route, each answering the route's typed
//! answer or a [`ClientError`].
//!
//! Every request carries the member's bearer token and `User-Agent: yw/<version>`, connects
//! within 2 s and is answered within 5 s unless [`ClientOptions`] say otherwise, each sending with
//! limits of its own. Only what the options allow is sent once more: a `GET`, or a request whose
//! repeat changes nothing the first did not, when its connection could not be opened in time and
//! so nothing was sent; and a `GET`, or a change that names itself by a key, also when its
//! connection was reset, since only those are answered the same however often the server saw them. A caller decides what any other failure means
//! for it. The event stream is the one long-lived request; it has no total limit, notices a silent
//! connection by its read limit, and reconnects where it left off.

mod files;
mod news;
mod notes;
mod run_asks;
mod run_changes;
mod run_orders;
mod run_words;

use std::collections::VecDeque;
use std::error::Error as _;
use std::time::Duration;

use futures_util::stream::{self, BoxStream, Stream, StreamExt};
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderValue};
use reqwest::{Method, RequestBuilder};
use serde::Deserialize;
use serde::Serialize;
use serde::de::DeserializeOwned;

use yw_domain::edit::ReportedEdits;
use yw_domain::handle::Handle;
use yw_domain::ids::{EventId, GrantId, HoldId, ItemId, MessageId, SessionId, ThreadId};
use yw_domain::item::{ExternalRef, ItemKey};
use yw_domain::notify::ChannelKind;
use yw_domain::report::{DayReport, MachineId};
use yw_domain::session::CheckoutToken;
use yw_domain::settings::SettingsDocument;

use crate::api::{
    Acked, AddDependency, ClaimRequest, Claimed, CreatedItem, Delivered, DependencyChange,
    DropPrRequest, EditCheck, EditCheckRequest, Ended, Enrolled, Event, EventPage, Followed,
    GrantAskRequest, GrantAsked, GrantRequest, Granted, Heartbeat, Inbox, InboxRequest, Item,
    ItemDetail, ItemFilter, Items, ListedItem, MarkedRead, Me, Member, MessageStatus,
    NarrowRequest, Narrowed, NewItem, NewMember, OnBranch, PostMessage, Posted, ReadTogether,
    ReadTogetherBody, ReadyList, RegisterSession, ReviewRequest, Reviewed, Revoked, SearchFound,
    SearchRequest, Session, SettingsApplied, StartThread, StartThreadBody, Started, Status,
    TakeOverRequest, TakenOver, ThreadDetail, Threads, TokenRevoked, UnlinkRequest, Unlinked,
    Versions,
};
use crate::api::{
    BeatWorktreesRequest, ForceReleaseWorktreeRequest, ReleaseWorktreeRequest, SessionEnded,
    TakeWorktreeRequest, TookWorktree, WorktreeForced, WorktreeReleased, Worktrees,
    WorktreesBeaten,
};
use crate::api::{ConfirmAnswer, ConfirmChannel, NotifyChannels, SetChannel, SetChannelAnswer};
use crate::api::{
    Dropped, EditRequest, Edited, EvidenceGiven, EvidenceRequest, Finished, History, HoldRecorded,
    HoldRequest, ItemsPage, ItemsQuery, Lifted, LinkRequest, Linked, MoveRequest, Moved,
    NoteRequest, Noted, PageRequest, Published, ReasonRequest, StageRequest, Staged,
};
use crate::api::{
    Escalated, EscalationRequest, FeedbackGiven, FeedbackRequest, ForceReleaseSlotRequest,
    MemberRemoved, ReleaseSlotRequest, SlotAnswer, SlotForced, SlotReleased, SlotTakenOver, Slots,
    TakeOverSlotRequest, TakeSlotRequest, ThreadDeleted, Took,
};
use crate::api::{
    RunReportTaken, RunReviewAcknowledged, RunReviewRequest, RunSettled, RunSettlementRequest,
    RunStepsTaken,
};
use crate::api::{
    TrackerActionAnswer, TrackerCommentRequest, TrackerLabelRequest, TrackerSecret,
    TrackerStatusAnswer, TrackerTokenAnswer, TrackerTokenCleared, TrackerTokens,
};
use crate::error::{ClientError, Response, decode};
use crate::server_url::ServerUrl;
use crate::sse::{Frame, FrameReader};
use crate::token::Token;
use time::OffsetDateTime;
use yw_domain::ids::RunId;
use yw_domain::run::step::RunStep;
use yw_domain::run::{RunKey, RunReport};
use yw_domain::slot::SlotName;

/// The `User-Agent` of every request.
pub const USER_AGENT: &str = concat!("yw/", env!("CARGO_PKG_VERSION"));

/// The header a reconnecting stream sends with the id of the last event it received.
const LAST_EVENT_ID: &str = "last-event-id";

/// The time limits of the client's requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientOptions {
    /// How long a connection may take to open.
    pub connect_timeout: Duration,
    /// How long a request may take in all, its answer read.
    pub timeout: Duration,
    /// How long the event stream may stay silent before it is reopened; the server sends a
    /// keep-alive comment well within it.
    pub stream_silence: Duration,
    /// The first wait before the event stream reconnects; it doubles up to `stream_backoff_max`.
    pub stream_backoff: Duration,
    /// The longest wait before the event stream reconnects.
    pub stream_backoff_max: Duration,
    /// Whether a request is sent once more when its connection is lost: a `GET`, or a route
    /// documented as one whose repeat changes nothing, when its connection could not be opened in
    /// time; a `GET` or a change that names itself by a key when its connection was reset.
    pub retry_lost_connection: bool,
}

impl Default for ClientOptions {
    /// The limits of a caller someone waits on: an agent's tool call or git's hook. Nothing is
    /// retried.
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(2),
            timeout: Duration::from_secs(5),
            stream_silence: Duration::from_secs(60),
            stream_backoff: Duration::from_secs(1),
            stream_backoff_max: Duration::from_secs(30),
            retry_lost_connection: false,
        }
    }
}

impl ClientOptions {
    /// The limits of a command a person runs and watches: 5 s to connect and 20 s in all for each
    /// sending, longer than the server's own 10 s limit on a request, and a request sent once more
    /// when its connection is lost as [`ClientOptions::retry_lost_connection`] says, so that one
    /// request may take up to 40 s.
    pub fn for_person() -> Self {
        Self {
            connect_timeout: Duration::from_secs(5),
            timeout: Duration::from_secs(20),
            retry_lost_connection: true,
            ..Self::default()
        }
    }

    /// The limits of a client that sends or reads files: a person's, and 130 s in all for each
    /// sending, longer than the server's own 120 s limit on a request that carries one.
    pub fn for_files() -> Self {
        Self {
            timeout: Duration::from_secs(130),
            ..Self::for_person()
        }
    }
}

/// What a request was answered with, before it is decoded.
struct Answer {
    status: u16,
    content_type: Option<String>,
    body: Vec<u8>,
}

/// A member's connection to one server.
#[derive(Debug, Clone)]
pub struct Client {
    http: reqwest::Client,
    stream_http: reqwest::Client,
    server: ServerUrl,
    token: Token,
    options: ClientOptions,
}

#[derive(Deserialize)]
struct MembersAnswer {
    members: Vec<Member>,
}

#[derive(Serialize)]
struct HeartbeatBody<'a> {
    session_id: SessionId,
    #[serde(skip_serializing_if = "Option::is_none")]
    checkout: Option<&'a CheckoutToken>,
    #[serde(flatten)]
    on: Option<&'a OnBranch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    machine: Option<&'a MachineId>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    reports: &'a [DayReport],
    edits: &'a ReportedEdits,
}

#[derive(Serialize)]
struct ThreadsQuery {
    #[serde(skip_serializing_if = "Option::is_none")]
    item: Option<ItemId>,
}

#[derive(Serialize)]
struct EventsQuery {
    after: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<usize>,
}

#[derive(Serialize, Deserialize)]
struct Empty {}

#[derive(Serialize)]
struct DeliverBody {
    session_id: SessionId,
    #[serde(
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    until: Option<OffsetDateTime>,
}

#[derive(Serialize)]
struct RunBody {
    run_id: RunId,
}

#[derive(Serialize)]
struct WorktreesQuery<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    machine: Option<&'a MachineId>,
}

/// The path of a slot's route, its name kept one segment.
fn slot_path(slot: &SlotName, rest: &str) -> String {
    format!("/v1/slots/{}{rest}", percent_encode_segment(slot.as_str()))
}

impl Client {
    /// A client of `server` that signs in with `token`.
    ///
    /// # Errors
    /// [`ClientError::Network`] when the TLS stack cannot be set up on this machine.
    pub fn new(
        server: ServerUrl,
        token: Token,
        options: ClientOptions,
    ) -> Result<Self, ClientError> {
        install_crypto_provider();
        let setup_failed = |error: reqwest::Error| {
            tracing::debug!(error = %error, "the HTTP client could not be built");
            ClientError::Network {
                server: server.to_string(),
            }
        };
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(options.connect_timeout)
            .timeout(options.timeout)
            .build()
            .map_err(setup_failed)?;
        let stream_http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(options.connect_timeout)
            .read_timeout(options.stream_silence)
            .build()
            .map_err(setup_failed)?;
        Ok(Self {
            http,
            stream_http,
            server,
            token,
            options,
        })
    }

    /// Connects as the same member through independent HTTP pools, for use on another runtime.
    ///
    /// # Errors
    /// [ClientError::Network] when the TLS stack cannot be set up on this machine.
    pub fn separate(&self, options: ClientOptions) -> Result<Self, ClientError> {
        Self::new(self.server.clone(), self.token.clone(), options)
    }

    /// The server this client talks to.
    pub fn server(&self) -> &ServerUrl {
        &self.server
    }

    /// `GET /v1/version`: the versions the server serves and recommends. The server answers it to a
    /// client of any version.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn versions(&self) -> Result<Versions, ClientError> {
        self.send(self.request(Method::GET, "/v1/version")).await
    }

    /// `GET /v1/me`: the caller, their project, its repositories and settings.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn me(&self) -> Result<Me, ClientError> {
        self.send(self.request(Method::GET, "/v1/me")).await
    }

    /// `GET /v1/members`: the project's members, ordered by handle.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn members(&self) -> Result<Vec<Member>, ClientError> {
        let answer: MembersAnswer = self.send(self.request(Method::GET, "/v1/members")).await?;
        Ok(answer.members)
    }

    /// `POST /v1/sessions`: registers a session, or updates the one of the same label, which keeps
    /// its id.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn register_session(
        &self,
        session: &RegisterSession,
    ) -> Result<Session, ClientError> {
        self.send_repeatable(self.request(Method::POST, "/v1/sessions").json(session))
            .await
    }

    /// `POST /v1/heartbeat`: a session's sign of life from the checkout `checkout` names, on a
    /// branch when `on` names one, carrying what the machine `machine` counted on the days of
    /// `reports` and the edits its hooks let through without asking since the last heartbeat that
    /// reported them, `edits`, which refresh the claims they were made under. A heartbeat that
    /// names no checkout records no branch.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn heartbeat(
        &self,
        session: SessionId,
        checkout: Option<&CheckoutToken>,
        on: Option<&OnBranch>,
        machine: Option<&MachineId>,
        reports: &[DayReport],
        edits: &ReportedEdits,
    ) -> Result<Heartbeat, ClientError> {
        let body = HeartbeatBody {
            session_id: session,
            checkout,
            on,
            machine,
            reports,
            edits,
        };
        self.send(self.request(Method::POST, "/v1/heartbeat").json(&body))
            .await
    }

    /// `GET /v1/items`: the items every given filter matches, ordered by id.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn items(&self, filter: &ItemFilter) -> Result<Vec<Item>, ClientError> {
        let answer: Items = self
            .send(self.request(Method::GET, "/v1/items").query(filter))
            .await?;
        Ok(answer.items)
    }

    /// `GET /v1/items` page by page: a page of the items every given filter matches, in queue
    /// order.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that does not know what an item is part of when
    /// the query asks for the parts of one: it answers every item; [`ClientError`].
    pub async fn items_page(&self, query: &ItemsQuery) -> Result<ItemsPage, ClientError> {
        let page: ItemsPage = self
            .send(self.request(Method::GET, "/v1/items").query(query))
            .await?;
        let asked = |listed: &ListedItem| query.parent.is_none() || listed.parent == query.parent;
        if !page.items.iter().all(asked) {
            return Err(self.too_old());
        }
        Ok(page)
    }

    /// The item carrying this reference, if one does.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn find_item(&self, reference: &ExternalRef) -> Result<Option<Item>, ClientError> {
        let filter = ItemFilter {
            external_ref: Some(reference.clone()),
            ..ItemFilter::default()
        };
        Ok(self.items(&filter).await?.into_iter().next())
    }

    /// The local id of the item a key names: a local id as it is, a reference looked up.
    ///
    /// # Errors
    /// A `not_found` [`ClientError::Refused`] when no item carries the reference; [`ClientError`].
    pub async fn resolve(&self, key: &ItemKey) -> Result<ItemId, ClientError> {
        match key {
            ItemKey::Local(id) => Ok(*id),
            ItemKey::External(reference) => match self.find_item(reference).await? {
                Some(item) => Ok(item.id),
                None => Err(ClientError::not_found(format!(
                    "There is no work item {reference}; create it with yw new {reference}."
                ))),
            },
        }
    }

    /// `GET /v1/items/{id}`: an item and its claim.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn item(&self, id: ItemId) -> Result<ItemDetail, ClientError> {
        self.send(self.request(Method::GET, &format!("/v1/items/{id}")))
            .await
    }

    /// `POST /v1/items`: creates an item, or answers the one its reference already names.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that takes no parent when the item names one;
    /// [`ClientError`].
    pub async fn create_item(&self, item: &NewItem) -> Result<CreatedItem, ClientError> {
        let request = self.request(Method::POST, "/v1/items").json(item);
        let answer = if item.external_ref.is_some() {
            self.send_repeatable(request).await
        } else {
            self.send(request).await
        };
        self.newer_field(item.parent.is_some(), answer)
    }

    /// `POST /v1/items/{id}/claim`: claims the item, or renews the caller's own claim.
    ///
    /// # Errors
    /// [`ClientError::Conflict`] when another member is in the way; [`ClientError`].
    pub async fn claim(&self, id: ItemId, claim: &ClaimRequest) -> Result<Claimed, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/claim"))
                .json(claim),
        )
        .await
    }

    /// Whether this server supports claiming with a managed run's worktree hold.
    /// # Errors
    /// [`ClientError`] when the server could not answer the capability check.
    pub async fn run_pool_supported(&self) -> Result<bool, ClientError> {
        #[derive(Deserialize)]
        struct Capabilities {
            pool: bool,
        }
        let answer = self
            .send::<Capabilities>(self.request(Method::GET, "/v1/runs/capabilities"))
            .await;
        match self.newer_route(answer) {
            Ok(capabilities) => Ok(capabilities.pool),
            Err(ClientError::ServerTooOld { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// `PUT /v1/runs/{run}`: says where a run on the caller's machine stands. Sent again, it changes
    /// nothing more.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no runs; [`ClientError`].
    pub async fn report_run(
        &self,
        run: &RunKey,
        report: &RunReport,
    ) -> Result<RunReportTaken, ClientError> {
        let answer = self
            .send_repeatable(
                self.request(Method::PUT, &format!("/v1/runs/{run}"))
                    .json(report),
            )
            .await;
        self.newer_route(answer)
    }

    /// Sends steps of a run of this member, in the order of their numbers; with none, asks how far
    /// they were taken.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no steps; [`ClientError`].
    pub async fn send_run_steps(
        &self,
        run: &RunKey,
        steps: &[RunStep],
    ) -> Result<RunStepsTaken, ClientError> {
        #[derive(Serialize)]
        struct Steps<'a> {
            steps: &'a [RunStep],
        }
        let answer = self
            .send_repeatable(
                self.request(Method::POST, &format!("/v1/runs/{run}/steps"))
                    .json(&Steps { steps }),
            )
            .await;
        self.newer_route(answer)
    }

    /// Claims the item with the session and worktree hold of a managed run.
    /// # Errors
    /// [`ClientError`] when ownership cannot be verified or the request fails.
    pub async fn claim_for_run(
        &self,
        id: ItemId,
        request: &ClaimRequest,
        run: &str,
    ) -> Result<Claimed, ClientError> {
        #[derive(Serialize)]
        struct RunClaim<'a> {
            #[serde(flatten)]
            claim: &'a ClaimRequest,
            run: &'a str,
        }
        let answer = self
            .send(
                self.request(Method::POST, &format!("/v1/items/{id}/claim-for-run"))
                    .json(&RunClaim {
                        claim: request,
                        run,
                    }),
            )
            .await;
        self.newer_route(answer)
    }

    /// `POST /v1/items/{id}/claim/narrow`: gives areas of the caller's claim up; an area another
    /// claim waited for is handed over to it.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn narrow(
        &self,
        id: ItemId,
        narrow: &NarrowRequest,
    ) -> Result<Narrowed, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/items/{id}/claim/narrow"))
                .json(narrow),
        )
        .await
    }

    /// `POST /v1/items/{id}/takeover`: takes over another member's stale claim. A request without a
    /// reason is sent without the field; a server before 0.1.11 refuses it, and that refusal comes
    /// back as it is.
    ///
    /// # Errors
    /// [`ClientError::Conflict`] when the claim is not stale; [`ClientError`].
    pub async fn take_over(
        &self,
        id: ItemId,
        takeover: &TakeOverRequest,
    ) -> Result<TakenOver, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/takeover"))
                .json(takeover),
        )
        .await
    }

    /// `POST /v1/items/{id}/release`: releases the caller's claim.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn release(&self, id: ItemId) -> Result<Ended, ClientError> {
        self.send(self.request(Method::POST, &format!("/v1/items/{id}/release")))
            .await
    }

    /// Releases only the working claim of the named session and claim start time.
    ///
    /// # Errors
    /// `no_claim` when the expected claim no longer exists, or a request failure.
    pub async fn release_owned(
        &self,
        id: ItemId,
        owner: &crate::api::OwnedClaim,
    ) -> Result<Ended, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/release-owned"))
                .json(owner),
        )
        .await
    }

    /// Releases a working claim only if the session first acquired it.
    ///
    /// # Errors
    /// `no_claim` when the expected acquisition cannot be confirmed, or a request failure.
    pub async fn release_acquired(
        &self,
        id: ItemId,
        session: SessionId,
    ) -> Result<Ended, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/release-owned"))
                .json(&serde_json::json!({"session_id": session})),
        )
        .await
    }

    /// `POST /v1/items/{id}/done`: completes the caller's claim, with the evidence when given.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn done(
        &self,
        id: ItemId,
        evidence: Option<&EvidenceRequest>,
    ) -> Result<Ended, ClientError> {
        let request = self.request(Method::POST, &format!("/v1/items/{id}/done"));
        let request = match evidence {
            Some(evidence) => request.json(evidence),
            None => request,
        };
        self.send(request).await
    }

    /// `POST /v1/items/{id}/evidence`: gives evidence to a completed item.
    ///
    /// # Errors
    /// [`ClientError`]; `evidence_not_accepted` for an item that is not done.
    pub async fn give_evidence(
        &self,
        id: ItemId,
        evidence: &EvidenceRequest,
    ) -> Result<EvidenceGiven, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/items/{id}/evidence"))
                .json(evidence),
        )
        .await
    }

    /// Completes the caller's claim with the evidence; an item that has no claim to complete
    /// takes the evidence as further proof when it is done already. An item that is neither is
    /// refused as the completion refused it.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn finish(
        &self,
        id: ItemId,
        evidence: &EvidenceRequest,
    ) -> Result<Finished, ClientError> {
        match self.done(id, Some(evidence)).await {
            Ok(ended) => Ok(Finished::Completed(Box::new(ended))),
            Err(refused) if refused.code() == "no_claim" => {
                match self.give_evidence(id, evidence).await {
                    Ok(given) => Ok(Finished::EvidenceGiven(given)),
                    Err(not_done) if not_done.code() == "evidence_not_accepted" => Err(refused),
                    Err(error) => Err(error),
                }
            }
            Err(error) => Err(error),
        }
    }

    /// `PATCH /v1/items/{id}`: changes the item's fields, for a reason.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that takes no parent when the edit names one;
    /// [`ClientError`].
    pub async fn edit_item(&self, id: ItemId, edit: &EditRequest) -> Result<Edited, ClientError> {
        let answer = self
            .send(
                self.request(Method::PATCH, &format!("/v1/items/{id}"))
                    .json(edit),
            )
            .await;
        self.newer_field(edit.parent.is_some(), answer)
    }

    /// `POST /v1/items/{id}/move`: moves the item in the queue, for a reason.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn move_item(&self, id: ItemId, to: &MoveRequest) -> Result<Moved, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/move"))
                .json(to),
        )
        .await
    }

    /// `POST /v1/items/{id}/holds`: holds the item, or records the dependency waiting until
    /// another item is done means.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn hold(&self, id: ItemId, hold: &HoldRequest) -> Result<HoldRecorded, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/holds"))
                .json(hold),
        )
        .await
    }

    /// Records or replays the needs-person hold for one run question turn.
    ///
    /// # Errors
    /// A client error if the server refuses or cannot confirm the hold.
    pub async fn hold_run_question(
        &self,
        id: ItemId,
        run: &str,
        turn: u32,
    ) -> Result<HoldRecorded, ClientError> {
        let answer = self
            .send_repeatable(
                self.request(Method::POST, &format!("/v1/items/{id}/run-question-hold"))
                    .json(&serde_json::json!({"run": run, "turn": turn})),
            )
            .await;
        self.newer_route(answer)
    }

    /// Finds the current hold for this member's run question without paging the item.
    ///
    /// # Errors
    /// A client error if the server refuses or cannot confirm the lookup.
    pub async fn find_run_question_hold(
        &self,
        id: ItemId,
        run: &str,
        turn: u32,
    ) -> Result<Option<HoldId>, ClientError> {
        #[derive(Deserialize)]
        struct Found {
            hold: Option<HoldId>,
        }
        let answer = self
            .send::<Found>(
                self.request(Method::GET, &format!("/v1/items/{id}/run-question-hold"))
                    .query(&serde_json::json!({"run": run, "turn": turn})),
            )
            .await;
        self.newer_route(answer).map(|answer| answer.hold)
    }

    /// `DELETE /v1/items/{id}/holds/{hold}`: lifts one of the item's holds, for a reason.
    ///
    /// # Errors
    /// [`ClientError`]; `hold_not_found` for a hold the item does not hold.
    pub async fn lift(
        &self,
        id: ItemId,
        hold: HoldId,
        reason: &ReasonRequest,
    ) -> Result<Lifted, ClientError> {
        self.send(
            self.request(Method::DELETE, &format!("/v1/items/{id}/holds/{hold}"))
                .query(reason),
        )
        .await
    }

    /// `POST /v1/items/{id}/notes`: adds a note to the item. One with a key is sent again when its
    /// answer is lost, and answered by the note the first one made.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no files when the note shows some or
    /// has a key; `file_gone` for files that no longer wait for a note; [`ClientError`].
    pub async fn note(&self, id: ItemId, note: &NoteRequest) -> Result<Noted, ClientError> {
        let request = self
            .request(Method::POST, &format!("/v1/items/{id}/notes"))
            .json(note);
        let repeat = if note.key.is_some() {
            Repeat::Keyed
        } else {
            Repeat::Once
        };
        let is_newer = !note.files.is_empty() || note.key.is_some();
        self.newer_field(is_newer, self.exchange(request, repeat).await)
    }

    /// Lists the signed-in member's pending run questions and their answers.
    ///
    /// # Errors
    /// The request could not be completed or the server does not support run questions.
    pub async fn run_questions(&self) -> Result<crate::api::RunQuestions, ClientError> {
        let answer = self
            .send(self.request(Method::GET, "/v1/run-questions"))
            .await;
        self.newer_route(answer)
    }

    /// Records or replays one unpublished note for a run's question turn.
    ///
    /// # Errors
    /// A client error if the server refuses the note or cannot confirm it.
    pub async fn note_run_turn(
        &self,
        id: ItemId,
        run: &str,
        turn: u32,
        kind: crate::api::RunNoteKind,
        text: &str,
    ) -> Result<Noted, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/notes"))
                .json(&serde_json::json!({"text": text, "run_note": {"run": run, "turn": turn, "kind": kind}})),
        )
        .await
    }

    /// `POST /v1/items/{id}/stage`: moves a claimed item's work to another stage, for a reason.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn set_stage(&self, id: ItemId, stage: &StageRequest) -> Result<Staged, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/items/{id}/stage"))
                .json(stage),
        )
        .await
    }

    /// `POST /v1/items/{id}/drop`: drops an open item, for a reason.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn drop_item(
        &self,
        id: ItemId,
        reason: &ReasonRequest,
    ) -> Result<Dropped, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/drop"))
                .json(reason),
        )
        .await
    }

    /// `POST /v1/items/{id}/publish`: opens the item's issue in the project's tracker.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn publish(&self, id: ItemId) -> Result<Published, ClientError> {
        self.send(self.request(Method::POST, &format!("/v1/items/{id}/publish")))
            .await
    }

    /// `POST /v1/items/{id}/links`: links the item to another.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn link(&self, id: ItemId, link: &LinkRequest) -> Result<Linked, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/items/{id}/links"))
                .json(link),
        )
        .await
    }

    /// `DELETE /v1/items/{id}/links`: takes back how the item relates to another, for a reason.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that takes no link back; `link_stays` for a
    /// `same` link; [`ClientError`].
    pub async fn unlink(&self, id: ItemId, link: &UnlinkRequest) -> Result<Unlinked, ClientError> {
        let answer = self
            .send_repeatable(
                self.request(Method::DELETE, &format!("/v1/items/{id}/links"))
                    .query(link),
            )
            .await;
        self.newer_route(answer)
    }

    /// `GET /v1/items/{id}/history`: a page of the item's history, newest first.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn history(&self, id: ItemId, page: &PageRequest) -> Result<History, ClientError> {
        self.send(
            self.request(Method::GET, &format!("/v1/items/{id}/history"))
                .query(page),
        )
        .await
    }

    /// `POST /v1/items/{id}/review`: records a pull request on the caller's claim, which waits in
    /// review from then on.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn review(
        &self,
        id: ItemId,
        review: &ReviewRequest,
    ) -> Result<Reviewed, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/review"))
                .json(review),
        )
        .await
    }

    /// Records a run's pull request only on its original claim or confirms an earlier end.
    ///
    /// # Errors
    /// A client error when the association cannot be confirmed.
    pub async fn record_run_review(
        &self,
        id: ItemId,
        review: &RunReviewRequest,
    ) -> Result<RunReviewAcknowledged, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/items/{id}/review/run"))
                .json(review),
        )
        .await
    }

    /// Settles only the original claim against the exact pull request.
    ///
    /// # Errors
    /// A client error when the original association or observed end cannot be confirmed.
    pub async fn settle_run_review(
        &self,
        id: ItemId,
        settlement: &RunSettlementRequest,
    ) -> Result<RunSettled, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/items/{id}/review/run/settle"))
                .json(settlement),
        )
        .await
    }

    /// `POST /v1/items/{id}/review/drop`: removes a pull request the caller recorded on their
    /// claim by mistake; with none left the claim is worked on again.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn drop_pr(&self, id: ItemId, drop: &DropPrRequest) -> Result<Reviewed, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/review/drop"))
                .json(drop),
        )
        .await
    }

    /// `GET /v1/search`: the items a phrase finds, best first.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn search(&self, search: &SearchRequest) -> Result<SearchFound, ClientError> {
        self.send(self.request(Method::GET, "/v1/search").query(search))
            .await
    }

    /// `GET /v1/ready`: a page of the caller's ready list and the open items left out of it.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn ready(&self, page: &PageRequest) -> Result<ReadyList, ClientError> {
        self.send(self.request(Method::GET, "/v1/ready").query(page))
            .await
    }

    /// `POST /v1/items/{id}/dependencies`: records that the item is blocked by another.
    ///
    /// # Errors
    /// [`ClientError::Conflict`] for an edge that would close a cycle; [`ClientError`].
    pub async fn add_dependency(
        &self,
        id: ItemId,
        blocked_by: ItemId,
    ) -> Result<DependencyChange, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/items/{id}/dependencies"))
                .json(&AddDependency { blocked_by }),
        )
        .await
    }

    /// `DELETE /v1/items/{id}/dependencies`: removes that the item is blocked by another.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn remove_dependency(
        &self,
        id: ItemId,
        blocked_by: ItemId,
    ) -> Result<DependencyChange, ClientError> {
        self.send_repeatable(
            self.request(Method::DELETE, &format!("/v1/items/{id}/dependencies"))
                .query(&[("blocked_by", blocked_by.get())]),
        )
        .await
    }

    /// `GET /v1/status`: live claims, stale claims and held areas.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn status(&self) -> Result<Status, ClientError> {
        self.send(self.request(Method::GET, "/v1/status")).await
    }

    /// `POST /v1/edit-check`: a verdict per path, in the order asked.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn edit_check(&self, check: &EditCheckRequest) -> Result<EditCheck, ClientError> {
        self.send(self.request(Method::POST, "/v1/edit-check").json(check))
            .await
    }

    /// `POST /v1/grants`: lets another member edit inside an area the caller holds.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn grant(&self, grant: &GrantRequest) -> Result<Granted, ClientError> {
        self.send(self.request(Method::POST, "/v1/grants").json(grant))
            .await
    }

    /// `DELETE /v1/grants/{id}`: withdraws a grant, as its grantor or an admin.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn revoke_grant(&self, id: GrantId) -> Result<Revoked, ClientError> {
        self.send(self.request(Method::DELETE, &format!("/v1/grants/{id}")))
            .await
    }

    /// `POST /v1/grant-requests`: asks whoever holds an area for a grant there, for the caller's
    /// live claim on an item.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn ask_grant(&self, ask: &GrantAskRequest) -> Result<GrantAsked, ClientError> {
        self.send(self.request(Method::POST, "/v1/grant-requests").json(ask))
            .await
    }

    /// `POST /v1/threads`: starts a thread with its first message.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn start_thread(&self, start: &StartThread) -> Result<Started, ClientError> {
        self.send(
            self.request(Method::POST, "/v1/threads")
                .json(&StartThreadBody::of(start)),
        )
        .await
    }

    /// `POST /v1/threads/{id}/messages`: posts to a thread.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn post_message(
        &self,
        thread: ThreadId,
        message: &PostMessage,
    ) -> Result<Posted, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/threads/{thread}/messages"))
                .json(message),
        )
        .await
    }

    /// `GET /v1/threads`: the threads the caller may read, newest activity first; only those about
    /// `item`, when given.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn threads(&self, item: Option<ItemId>) -> Result<Threads, ClientError> {
        self.send(
            self.request(Method::GET, "/v1/threads")
                .query(&ThreadsQuery { item }),
        )
        .await
    }

    /// `GET /v1/inbox`: the threads waiting for the caller — only those with unread messages when
    /// asked — and, when asked, the messages awaiting their acknowledgement.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn inbox(&self, asked: InboxRequest) -> Result<Inbox, ClientError> {
        self.send(self.request(Method::GET, "/v1/inbox").query(&asked))
            .await
    }

    /// `POST /v1/messages/{id}/ack`: acknowledges a message the caller was sent.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn ack(&self, message: MessageId) -> Result<Acked, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/messages/{message}/ack"))
                .json(&Empty {}),
        )
        .await
    }

    /// `POST /v1/messages/{id}/deliver`: claims the delivery of a message to the agent of the
    /// caller's session `session`; the first of their sessions to claim it wins.
    ///
    /// # Errors
    /// A `delivered` refusal when one of the caller's sessions claimed it before; [`ClientError`].
    pub async fn deliver_message(
        &self,
        message: MessageId,
        session: SessionId,
    ) -> Result<Delivered, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/messages/{message}/deliver"))
                .json(&DeliverBody {
                    session_id: session,
                    until: None,
                }),
        )
        .await
    }

    /// `POST /v1/slots/{name}/offer/deliver`: claims the delivery of the slot's offer to the
    /// caller, ending at `until`, to the agent of their session `session`.
    ///
    /// # Errors
    /// A `delivered` refusal when it was claimed before, `offer_gone` when the offer no longer
    /// stands; [`ClientError`].
    pub async fn deliver_offer(
        &self,
        slot: &SlotName,
        until: OffsetDateTime,
        session: SessionId,
    ) -> Result<Delivered, ClientError> {
        self.send(
            self.request(Method::POST, &slot_path(slot, "/offer/deliver"))
                .json(&DeliverBody {
                    session_id: session,
                    until: Some(until),
                }),
        )
        .await
    }

    /// `GET /v1/messages/{id}/status`: who read and acknowledged a message the caller wrote.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn message_status(&self, message: MessageId) -> Result<MessageStatus, ClientError> {
        self.send(self.request(Method::GET, &format!("/v1/messages/{message}/status")))
            .await
    }

    /// `GET /v1/threads/{id}`: a thread with its messages. Reading does not mark it read.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn thread(&self, thread: ThreadId) -> Result<ThreadDetail, ClientError> {
        self.send(self.request(Method::GET, &format!("/v1/threads/{thread}")))
            .await
    }

    /// `POST /v1/threads/{id}/read`: marks a thread read.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn mark_read(&self, thread: ThreadId) -> Result<MarkedRead, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/threads/{thread}/read"))
                .json(&Empty {}),
        )
        .await
    }

    /// `POST /v1/threads/read`: marks read together every message yw wrote, or every message
    /// about a work item, that the caller may read.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn mark_read_together(&self, which: ReadTogether) -> Result<MarkedRead, ClientError> {
        self.send(
            self.request(Method::POST, "/v1/threads/read")
                .json(&ReadTogetherBody::of(which)),
        )
        .await
    }

    /// `GET /v1/events`: one page of the log after `after` (from the start when `None`), at most
    /// `limit` events (the server's page when `None`).
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn events(
        &self,
        after: Option<EventId>,
        limit: Option<usize>,
    ) -> Result<EventPage, ClientError> {
        let query = EventsQuery {
            after: after.map_or(0, EventId::get),
            limit,
        };
        self.send(self.request(Method::GET, "/v1/events").query(&query))
            .await
    }

    /// `GET /v1/events/stream`: the log as it grows, after `after` (from the newest event on when
    /// `None`). A dropped or silent connection is reopened after a growing pause, with the id of
    /// the last event received, so nothing is missed or repeated. Each time it is opened with no
    /// event to go on from, it yields [`Followed::FromHere`] first: whoever reads the state after
    /// that misses nothing. The stream ends after yielding a refusal: a revoked token, a forbidden
    /// caller.
    pub fn events_stream(
        &self,
        after: Option<EventId>,
    ) -> impl Stream<Item = Result<Followed, ClientError>> + Send + 'static {
        let follow = Follow {
            client: self.clone(),
            last: after,
            body: None,
            reader: FrameReader::default(),
            frames: VecDeque::new(),
            pause: self.options.stream_backoff,
            ended: false,
        };
        stream::unfold(follow, Follow::next)
    }

    /// `POST /v1/admin/members`: adds a member and answers their first token.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn add_member(&self, member: &NewMember) -> Result<Enrolled, ClientError> {
        self.send(self.request(Method::POST, "/v1/admin/members").json(member))
            .await
    }

    /// `POST /v1/admin/members/{handle}/tokens`: revokes every token of a member and issues one.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn rotate_token(&self, handle: &Handle) -> Result<Enrolled, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/admin/members/{handle}/tokens"))
                .json(&Empty {}),
        )
        .await
    }

    /// `DELETE /v1/admin/members/{handle}`: removes a member from the project, releasing what they
    /// held.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn remove_member(&self, handle: &Handle) -> Result<MemberRemoved, ClientError> {
        self.send(self.request(Method::DELETE, &format!("/v1/admin/members/{handle}")))
            .await
    }

    /// `DELETE /v1/admin/threads/{id}`: deletes a conversation with every message in it.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn delete_thread(&self, thread: ThreadId) -> Result<ThreadDeleted, ClientError> {
        self.send(self.request(Method::DELETE, &format!("/v1/admin/threads/{thread}")))
            .await
    }

    /// `POST /v1/feedback`: what the member's agent says of a refusal, or of a conflict it resolved
    /// by hand.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn feedback(&self, feedback: &FeedbackRequest) -> Result<FeedbackGiven, ClientError> {
        self.send(self.request(Method::POST, "/v1/feedback").json(feedback))
            .await
    }

    /// `POST /v1/escalations`: asks the project's arbiters to settle a dispute.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn escalate(&self, escalation: &EscalationRequest) -> Result<Escalated, ClientError> {
        self.send(
            self.request(Method::POST, "/v1/escalations")
                .json(escalation),
        )
        .await
    }

    /// `GET /v1/me/notify`: the caller's outside channels, one line for each kind.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that has no outside channels; [`ClientError`].
    pub async fn notify_channels(&self) -> Result<NotifyChannels, ClientError> {
        let request = self.request(Method::GET, "/v1/me/notify");
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `PUT /v1/me/notify/{kind}`: sets the caller's channel of the kind and has its code
    /// handed out.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that has no outside channels; [`ClientError`].
    pub async fn set_channel(
        &self,
        kind: ChannelKind,
        channel: &SetChannel,
    ) -> Result<SetChannelAnswer, ClientError> {
        let request = self
            .request(Method::PUT, &format!("/v1/me/notify/{}", kind.key()))
            .json(channel);
        self.newer_route(self.send(request).await)
    }

    /// `POST /v1/me/notify/confirm`: confirms the caller's pending channel whose code this is.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that has no outside channels; [`ClientError`].
    pub async fn confirm_channel(
        &self,
        confirm: &ConfirmChannel,
    ) -> Result<ConfirmAnswer, ClientError> {
        let request = self
            .request(Method::POST, "/v1/me/notify/confirm")
            .json(confirm);
        self.newer_route(self.send(request).await)
    }

    /// `DELETE /v1/me/notify/{kind}`: removes the caller's channel of the kind, if they have
    /// one; the server answers no content.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that has no outside channels; [`ClientError`].
    pub async fn remove_channel(&self, kind: ChannelKind) -> Result<(), ClientError> {
        let request = self.request(Method::DELETE, &format!("/v1/me/notify/{}", kind.key()));
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `PUT /v1/tracker/token`: stores the caller's GitHub token, sent as plain text, once GitHub
    /// says whose it is.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no tracker tokens; [`ClientError`].
    pub async fn set_tracker_token(
        &self,
        token: &TrackerSecret,
    ) -> Result<TrackerTokenAnswer, ClientError> {
        let request = self
            .request(Method::PUT, "/v1/tracker/token")
            .header(CONTENT_TYPE, HeaderValue::from_static("text/plain"))
            .body(token.expose().to_owned());
        self.newer_route(self.send(request).await)
    }

    /// `GET /v1/tracker/token`: where the caller's GitHub token stands.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no tracker tokens; [`ClientError`].
    pub async fn tracker_token(&self) -> Result<TrackerTokenAnswer, ClientError> {
        let request = self.request(Method::GET, "/v1/tracker/token");
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `DELETE /v1/tracker/token`: deletes the caller's GitHub token.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no tracker tokens; [`ClientError`].
    pub async fn clear_tracker_token(&self) -> Result<TrackerTokenCleared, ClientError> {
        let request = self.request(Method::DELETE, "/v1/tracker/token");
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `GET /v1/tracker/tokens`: where every person's GitHub token stands, for an admin.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no tracker tokens; [`ClientError`].
    pub async fn tracker_tokens(&self) -> Result<TrackerTokens, ClientError> {
        let request = self.request(Method::GET, "/v1/tracker/tokens");
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `GET /v1/tracker/status`: where the project's writes to the tracker stand.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that writes to no tracker; [`ClientError`].
    pub async fn tracker_status(&self) -> Result<TrackerStatusAnswer, ClientError> {
        let request = self.request(Method::GET, "/v1/tracker/status");
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `POST /v1/tracker/comments`: files a comment on an issue or a pull request under a key,
    /// posted in the caller's name once however often it is filed; sent again when its answer is
    /// lost, since the key makes that safe.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that files no such comment; [`ClientError`].
    pub async fn file_tracker_comment(
        &self,
        comment: &TrackerCommentRequest,
    ) -> Result<TrackerActionAnswer, ClientError> {
        let request = self
            .request(Method::POST, "/v1/tracker/comments")
            .json(comment);
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `POST /v1/tracker/labels`: queues a verified event's issue label once per item and run.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server without a label queue route; [`ClientError`]
    /// when the request could not be accepted.
    pub async fn file_tracker_label(
        &self,
        label: &TrackerLabelRequest,
    ) -> Result<TrackerActionAnswer, ClientError> {
        let request = self.request(Method::POST, "/v1/tracker/labels").json(label);
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `POST /v1/admin/tracker/actions/{id}/retry`: queues a blocked or failed write again, for
    /// its author or an admin.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that writes to no tracker; [`ClientError`].
    pub async fn retry_tracker_action(&self, id: u64) -> Result<TrackerActionAnswer, ClientError> {
        let request = self.request(
            Method::POST,
            &format!("/v1/admin/tracker/actions/{id}/retry"),
        );
        self.newer_route(self.send(request).await)
    }

    /// `POST /v1/admin/tracker/actions/{id}/cancel`: drops a write that has not been made, for
    /// its author or an admin.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that writes to no tracker; [`ClientError`].
    pub async fn cancel_tracker_action(&self, id: u64) -> Result<TrackerActionAnswer, ClientError> {
        let request = self.request(
            Method::POST,
            &format!("/v1/admin/tracker/actions/{id}/cancel"),
        );
        self.newer_route(self.send(request).await)
    }

    /// `DELETE /v1/admin/tokens/{prefix}`: revokes one token by its prefix.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn revoke_token(&self, prefix: &str) -> Result<TokenRevoked, ClientError> {
        let segment = percent_encode_segment(prefix);
        self.send_repeatable(self.request(Method::DELETE, &format!("/v1/admin/tokens/{segment}")))
            .await
    }

    /// `PUT /v1/admin/settings`: makes a settings document the project's settings.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn apply_settings(
        &self,
        settings: &SettingsDocument,
    ) -> Result<SettingsApplied, ClientError> {
        self.send_repeatable(
            self.request(Method::PUT, "/v1/admin/settings")
                .json(settings),
        )
        .await
    }

    /// `POST /v1/admin/items/{id}/force-release`: ends any member's claim on an item.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn force_release(&self, id: ItemId) -> Result<Ended, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/admin/items/{id}/force-release"))
                .json(&Empty {}),
        )
        .await
    }

    /// `GET /v1/slots`: every declared slot and where its group stands.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn slots(&self) -> Result<Slots, ClientError> {
        self.send(self.request(Method::GET, "/v1/slots")).await
    }

    /// `GET /v1/slots/{name}`: one slot, fresh.
    ///
    /// # Errors
    /// An `unknown_slot` refusal; [`ClientError`].
    pub async fn slot(&self, slot: &SlotName) -> Result<SlotAnswer, ClientError> {
        self.send(self.request(Method::GET, &slot_path(slot, "")))
            .await
    }

    /// `POST /v1/slots/{name}/take`: takes the slot, renews the caller's hold, or queues them.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn take_slot(
        &self,
        slot: &SlotName,
        take: &TakeSlotRequest,
    ) -> Result<Took, ClientError> {
        self.send(
            self.request(Method::POST, &slot_path(slot, "/take"))
                .json(take),
        )
        .await
    }

    /// `POST /v1/slots/{name}/release`: the holder releases the slot.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn release_slot(
        &self,
        slot: &SlotName,
        release: &ReleaseSlotRequest,
    ) -> Result<SlotReleased, ClientError> {
        self.send(
            self.request(Method::POST, &slot_path(slot, "/release"))
                .json(release),
        )
        .await
    }

    /// `POST /v1/slots/{name}/leave`: the caller leaves the queue or gives up the offer.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn leave_slot(&self, slot: &SlotName) -> Result<SlotAnswer, ClientError> {
        self.send(
            self.request(Method::POST, &slot_path(slot, "/leave"))
                .json(&Empty {}),
        )
        .await
    }

    /// `POST /v1/slots/{name}/heartbeat`: the run holding the slot is alive.
    ///
    /// # Errors
    /// A `taken_over` or `run_ended` refusal when the run's hold is gone; [`ClientError`].
    pub async fn slot_heartbeat(
        &self,
        slot: &SlotName,
        run: RunId,
    ) -> Result<SlotAnswer, ClientError> {
        self.send(
            self.request(Method::POST, &slot_path(slot, "/heartbeat"))
                .json(&RunBody { run_id: run }),
        )
        .await
    }

    /// `POST /v1/slots/{name}/takeover`: takes over another member's stalled hold.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn take_over_slot(
        &self,
        slot: &SlotName,
        takeover: &TakeOverSlotRequest,
    ) -> Result<SlotTakenOver, ClientError> {
        self.send(
            self.request(Method::POST, &slot_path(slot, "/takeover"))
                .json(takeover),
        )
        .await
    }

    /// `POST /v1/admin/slots/{name}/force-release`: an admin ends any member's hold.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn force_release_slot(
        &self,
        slot: &SlotName,
        force: &ForceReleaseSlotRequest,
    ) -> Result<SlotForced, ClientError> {
        let path = format!(
            "/v1/admin/slots/{}/force-release",
            percent_encode_segment(slot.as_str())
        );
        self.send(self.request(Method::POST, &path).json(force))
            .await
    }

    /// `GET /v1/worktrees`: the caller's own worktree pools with a hold — only those on `machine`
    /// when it is named — and every member's holds as the board shows them.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that lends no worktrees; [`ClientError`].
    pub async fn worktrees(&self, machine: Option<&MachineId>) -> Result<Worktrees, ClientError> {
        let request = self
            .request(Method::GET, "/v1/worktrees")
            .query(&WorktreesQuery { machine });
        self.newer_route(self.send(request).await)
    }

    /// `POST /v1/worktrees/take`: the holder's worktree again, else the first of the names nobody
    /// holds, else a busy answer naming each hold. Sent once: a lost answer is asked again by the
    /// caller, and the same holder asking again gets the same worktree.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that lends no worktrees; a
    /// `worktree_names_invalid` refusal; [`ClientError`].
    pub async fn take_worktree(
        &self,
        take: &TakeWorktreeRequest,
    ) -> Result<TookWorktree, ClientError> {
        let request = self.request(Method::POST, "/v1/worktrees/take").json(take);
        self.newer_route(self.send(request).await)
    }

    /// `POST /v1/worktrees/release`: ends a hold of the caller's pool, by worktree or by holder.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that lends no worktrees; a `worktree_not_held`
    /// conflict; [`ClientError`].
    pub async fn release_worktree(
        &self,
        release: &ReleaseWorktreeRequest,
    ) -> Result<WorktreeReleased, ClientError> {
        let request = self
            .request(Method::POST, "/v1/worktrees/release")
            .json(release);
        self.newer_route(self.send(request).await)
    }

    /// `POST /v1/worktrees/beat`: the holders' signs of life. A repeat changes nothing the first
    /// did not, so a lost connection may send it once more.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that lends no worktrees; [`ClientError`].
    pub async fn beat_worktrees(
        &self,
        beats: &BeatWorktreesRequest,
    ) -> Result<WorktreesBeaten, ClientError> {
        let request = self.request(Method::POST, "/v1/worktrees/beat").json(beats);
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `POST /v1/sessions/{id}/end`: the caller's session ended, and every worktree hold of it and
    /// of its agents with it.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that lends no worktrees; [`ClientError`].
    pub async fn end_session(&self, session: SessionId) -> Result<SessionEnded, ClientError> {
        let request = self
            .request(Method::POST, &format!("/v1/sessions/{session}/end"))
            .json(&Empty {});
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `POST /v1/admin/worktrees/force-release`: an admin ends a member's hold of a worktree,
    /// named as the board names it.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that lends no worktrees; a `worktree_not_held`
    /// conflict; [`ClientError`].
    pub async fn force_release_worktree(
        &self,
        force: &ForceReleaseWorktreeRequest,
    ) -> Result<WorktreeForced, ClientError> {
        let request = self
            .request(Method::POST, "/v1/admin/worktrees/force-release")
            .json(force);
        self.newer_route(self.send(request).await)
    }

    /// The answer of a route newer servers added, a server without it named too old.
    fn newer_route<T>(&self, answer: Result<T, ClientError>) -> Result<T, ClientError> {
        answer.map_err(|error| error.of_newer_route(self.server.as_str()))
    }

    /// The answer to a body that, when `holds_newer`, holds a field newer servers added: a server
    /// that cannot read it named too old.
    fn newer_field<T>(
        &self,
        holds_newer: bool,
        answer: Result<T, ClientError>,
    ) -> Result<T, ClientError> {
        answer.map_err(|error| {
            if holds_newer {
                error.of_newer_field(self.server.as_str())
            } else {
                error
            }
        })
    }

    fn too_old(&self) -> ClientError {
        ClientError::ServerTooOld {
            server: self.server.as_str().to_owned(),
        }
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, self.server.route(path))
            .bearer_auth(self.token.expose())
            .header(ACCEPT, HeaderValue::from_static("application/json"))
    }

    /// Sends a request: a `GET` as a read, anything else once.
    async fn send<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T, ClientError> {
        self.exchange(request, Repeat::Once).await
    }

    /// Sends a request whose repeat changes nothing the first did not.
    async fn send_repeatable<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
    ) -> Result<T, ClientError> {
        self.exchange(request, Repeat::Repeatable).await
    }

    async fn exchange<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
        repeat: Repeat,
    ) -> Result<T, ClientError> {
        self.decoded(&self.answered(request, repeat).await?)
    }

    /// What an answer in JSON says: `T`, or why the server refused.
    fn decoded<T: DeserializeOwned>(&self, answer: &Answer) -> Result<T, ClientError> {
        decode(Response {
            server: self.server.as_str(),
            status: answer.status,
            content_type: answer.content_type.as_deref(),
            body: &answer.body,
        })
    }

    /// The answer to a request, which is sent once more when its connection is lost and `repeat`
    /// lets it.
    async fn answered(
        &self,
        request: RequestBuilder,
        repeat: Repeat,
    ) -> Result<Answer, ClientError> {
        let request = request.build().map_err(|error| self.failed(&error))?;
        let repeat = if request.method() == Method::GET {
            Repeat::Read
        } else {
            repeat
        };
        let spare = if self.options.retry_lost_connection {
            request.try_clone()
        } else {
            None
        };
        match (self.attempt(request).await, spare) {
            (Err(error), Some(spare))
                if lost(&error).is_some_and(|lost| sends_again(lost, repeat)) =>
            {
                tracing::debug!(error = %error, "the connection was lost; sending the request once more");
                self.attempt(spare).await
            }
            (answer, _) => answer,
        }
        .map_err(|error| self.failed(&error))
    }

    /// One sending of `request`, its answer read whole.
    async fn attempt(&self, request: reqwest::Request) -> Result<Answer, reqwest::Error> {
        let response = self.http.execute(request).await?;
        let status = response.status().as_u16();
        let content_type = content_type(&response);
        let body = response.bytes().await?.to_vec();
        Ok(Answer {
            status,
            content_type,
            body,
        })
    }

    fn failed(&self, error: &reqwest::Error) -> ClientError {
        tracing::debug!(error = %error, "a request to the server failed");
        let server = self.server.to_string();
        if error.is_timeout() {
            ClientError::Timeout { server }
        } else {
            ClientError::Network { server }
        }
    }
}

fn content_type(response: &reqwest::Response) -> Option<String> {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

/// Encodes a path segment so it stays one segment, whatever it holds.
fn percent_encode_segment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// How a request's connection was lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lost {
    /// It could not be opened in time: nothing was sent.
    Unopened,
    /// It was reset before the answer was read whole: the server may have acted on the request.
    Reset,
}

/// What sending a request again would do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Repeat {
    /// A read, answered the same however often the server sees it.
    Read,
    /// A change whose repeat changes nothing more, though its answer may say "nothing changed"
    /// where the first sending changed something.
    Repeatable,
    /// A change that names itself by a key: a repeat is answered with what the first one made.
    Keyed,
    /// A change sent once only.
    Once,
}

/// Whether a request is sent again after its connection was lost. A read and a change that names
/// itself by a key always are. A repeatable change is sent again only when nothing was sent, so that its answer never reports
/// as unchanged what the lost sending changed. Any other change never is.
fn sends_again(lost: Lost, repeat: Repeat) -> bool {
    match (lost, repeat) {
        (_, Repeat::Read | Repeat::Keyed) | (Lost::Unopened, Repeat::Repeatable) => true,
        (Lost::Reset, Repeat::Repeatable) | (_, Repeat::Once) => false,
    }
}

/// How the connection of a failed request was lost, when it was: not opened within the connect
/// limit, or reset before the answer was read whole.
fn lost(error: &reqwest::Error) -> Option<Lost> {
    if error.is_connect() && error.is_timeout() {
        return Some(Lost::Unopened);
    }
    let mut cause = error.source();
    while let Some(inner) = cause {
        if let Some(io) = inner.downcast_ref::<std::io::Error>()
            && matches!(
                io.kind(),
                std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
            )
        {
            return Some(Lost::Reset);
        }
        cause = inner.source();
    }
    None
}

/// Makes rustls use the `ring` provider for every TLS connection of this process, unless one is
/// already chosen.
pub(crate) fn install_crypto_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

/// The state of an event stream between two events.
struct Follow {
    client: Client,
    last: Option<EventId>,
    body: Option<BoxStream<'static, Result<Vec<u8>, reqwest::Error>>>,
    reader: FrameReader,
    frames: VecDeque<Frame>,
    pause: Duration,
    ended: bool,
}

/// What opening the stream came to.
enum Opened {
    Body(BoxStream<'static, Result<Vec<u8>, reqwest::Error>>),
    Retry,
    Refused(ClientError),
}

impl Follow {
    async fn next(mut self) -> Option<(Result<Followed, ClientError>, Self)> {
        if self.ended {
            return None;
        }
        loop {
            if let Some(frame) = self.frames.pop_front() {
                match serde_json::from_str::<Event>(&frame.data) {
                    Ok(event) => {
                        self.last = Some(event.id);
                        return Some((Ok(Followed::Event(Box::new(event))), self));
                    }
                    Err(error) => {
                        tracing::debug!(error = %error, "an event of the stream is not in a shape this client reads");
                        continue;
                    }
                }
            }
            let Some(body) = self.body.as_mut() else {
                match Self::open(&self.client, self.last).await {
                    Opened::Body(body) => {
                        self.body = Some(body);
                        self.pause = self.client.options.stream_backoff;
                        if self.last.is_none() {
                            return Some((Ok(Followed::FromHere), self));
                        }
                    }
                    Opened::Retry => self.wait().await,
                    Opened::Refused(error) => {
                        self.ended = true;
                        return Some((Err(error), self));
                    }
                }
                continue;
            };
            match body.next().await {
                Some(Ok(bytes)) => {
                    let frames = self.reader.push(&bytes);
                    self.frames.extend(frames);
                }
                Some(Err(error)) => {
                    tracing::debug!(error = %error, "the event stream broke; reopening it");
                    self.drop_connection();
                    self.wait().await;
                }
                None => {
                    self.drop_connection();
                    self.wait().await;
                }
            }
        }
    }

    fn drop_connection(&mut self) {
        self.body = None;
        self.reader = FrameReader::default();
    }

    async fn wait(&mut self) {
        tokio::time::sleep(self.pause).await;
        self.pause = (self.pause * 2).min(self.client.options.stream_backoff_max);
    }

    async fn open(client: &Client, last: Option<EventId>) -> Opened {
        let mut request = client
            .stream_http
            .get(client.server.route("/v1/events/stream"))
            .bearer_auth(client.token.expose())
            .header(ACCEPT, HeaderValue::from_static("text/event-stream"));
        if let Some(last) = last {
            request = request.header(LAST_EVENT_ID, last.get().to_string());
        }
        let response = match request.send().await {
            Ok(response) => response,
            Err(error) => {
                tracing::debug!(error = %error, "the event stream could not be opened");
                return Opened::Retry;
            }
        };
        let content_type = content_type(&response);
        let streaming = content_type
            .as_deref()
            .is_some_and(|value| value.starts_with("text/event-stream"));
        if response.status().is_success() && streaming {
            let body = response
                .bytes_stream()
                .map(|chunk| chunk.map(|bytes| bytes.to_vec()))
                .boxed();
            return Opened::Body(body);
        }
        let status = response.status().as_u16();
        let body = response.bytes().await.unwrap_or_default();
        let error = match decode::<AnyAnswer>(Response {
            server: client.server.as_str(),
            status,
            content_type: content_type.as_deref(),
            body: &body,
        }) {
            Ok(_) => ClientError::Unexpected {
                server: client.server.to_string(),
                status,
            },
            Err(error) => error,
        };
        if error.is_unavailable() && !matches!(error, ClientError::Outdated { .. }) {
            Opened::Retry
        } else {
            Opened::Refused(error)
        }
    }
}

/// Any JSON object: what a stream request answered instead of events.
#[derive(Deserialize)]
struct AnyAnswer {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_two_seconds_to_connect_and_five_in_all() {
        let options = ClientOptions::default();
        assert_eq!(options.connect_timeout, Duration::from_secs(2));
        assert_eq!(options.timeout, Duration::from_secs(5));
        assert!(!options.retry_lost_connection);
        assert!(USER_AGENT.starts_with("yw/"));
        assert_eq!(USER_AGENT, format!("yw/{}", env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn a_person_waits_longer_than_the_server_answers_and_a_lost_connection_is_tried_again() {
        let person = ClientOptions::for_person();
        assert_eq!(person.connect_timeout, Duration::from_secs(5));
        assert_eq!(person.timeout, Duration::from_secs(20));
        assert!(person.retry_lost_connection);
        let machine = ClientOptions::default();
        assert_eq!(person.stream_silence, machine.stream_silence);
        assert_eq!(person.stream_backoff, machine.stream_backoff);
        assert_eq!(person.stream_backoff_max, machine.stream_backoff_max);
    }

    #[test]
    fn a_read_is_sent_again_after_any_lost_connection_and_a_change_only_when_nothing_was_sent() {
        assert!(sends_again(Lost::Unopened, Repeat::Read));
        assert!(sends_again(Lost::Reset, Repeat::Read));
        assert!(sends_again(Lost::Unopened, Repeat::Repeatable));
        assert!(
            !sends_again(Lost::Reset, Repeat::Repeatable),
            "a reset may follow the change: its repeat would answer that nothing changed"
        );
        assert!(!sends_again(Lost::Unopened, Repeat::Once));
        assert!(!sends_again(Lost::Reset, Repeat::Once));
    }

    #[test]
    fn a_path_segment_stays_one_segment() {
        assert_eq!(percent_encode_segment("abcd1234"), "abcd1234");
        assert_eq!(percent_encode_segment("a/b?c#d"), "a%2Fb%3Fc%23d");
    }
}
