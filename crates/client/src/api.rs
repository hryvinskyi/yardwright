//! The requests the client sends and the answers it reads, typed after the server's JSON. Every
//! answer is parsed into these types before anything else sees it: a value that breaks a rule of
//! its domain type fails the parse, and the call reports an answer it does not understand.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::escalation::{EscalationReason, EscalationSubject};
use yw_domain::event::EventKind;
use yw_domain::handle::Handle;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{EventId, ItemId, MemberId, MessageId, SessionId, ThreadId};
use yw_domain::item::{ExternalRef, Title};
use yw_domain::member::{DisplayName, ExternalLogin, Role};
use yw_domain::message::SessionLabel;
use yw_domain::paths::{RelPath, RepoPath};
use yw_domain::project::ProjectSlug;
use yw_domain::radar::OverlapKind;
use yw_domain::repo::{RemoteUrl, RepoId};
use yw_domain::report::{Feedback, FeedbackReason, RefusalId, ReportDay, Tally};
use yw_domain::review::PrRef;
use yw_domain::session::{AgentLabel, HostName};
use yw_domain::settings::{ProjectSettings, SettingsDocument, SettingsError};
use yw_domain::slot::SlotName;

use crate::token::Token;

pub use crate::client::Followed;

mod claims;
mod edit_check;
mod files;
mod grants;
mod history;
mod item_changes;
mod item_context;
mod items;
mod news;
mod notes;
mod notify;
mod run_orders;
mod runs;
mod slots;
mod threads;
mod tracker;
mod worktrees;

pub use claims::{
    Announcement, BranchSource, Claim, ClaimKind, ClaimOutcome, ClaimRequest, Claimed,
    DropPrRequest, Ended, EvidenceGiven, EvidenceRequest, Finished, HandedOver, HeldItem, Hold,
    InsideWide, NarrowRequest, Narrowed, OwnedClaim, PendingArea, PendingNote, ReviewInfo,
    ReviewRequest, Reviewed, TakeOverRequest, TakenOver, WideArea, WideAreaState, WideClaim,
    WideRequest, WideScope, WorkState,
};
pub use edit_check::{
    EditCheck, EditCheckRequest, HeldReason, InWorktree, OnBranch, PathVerdict, RuleKind, Toucher,
    Verdict,
};
pub use files::{Attached, FileRemoved, ItemFile, ItemFiles, NewFile};
pub use grants::{
    AskOutcome, Grant, GrantAsk, GrantAskRequest, GrantAsked, GrantRequest, Granted, Revoked,
    decided_by,
};
pub use history::{HistoryEvent, NewerEvent};
pub use item_changes::{
    Dropped, EditRequest, Edited, EditedFields, History, HoldRecorded, HoldRequest, HoldUntil,
    Lifted, LinkRequest, Linked, MadeNote, MoveRequest, Moved, NoteRequest, Noted, QaRecorded,
    QaRequest, ReasonRequest, StageRequest, Staged, UnlinkRequest, Unlinked,
};
pub use item_context::{
    ItemContext, ItemDetail, ItemEvidence, ItemFootprint, ItemHold, ItemLink, ItemNote,
    ItemPullRequest, ItemQa, RelatedItem, SubtaskCount,
};
pub use items::{
    AddDependency, CreateOutcome, CreatedItem, DependencyChange, ExcludedItem, FoundItem, Issue,
    IssuePending, Item, ItemFilter, ItemName, Items, ItemsPage, ItemsQuery, ListedItem, NewItem,
    NotReady, PublishOutcome, Published, ReadyItem, ReadyList, SearchFound, SearchRequest,
    SimilarAnswerRequest, SimilarClosed,
};
pub use news::{Following, News, NewsEntry};
pub use notes::{ChangeNoteRequest, ChangedNote, ItemReaction, NoteRemoved, Reacted};
pub use notify::{
    ConfirmAnswer, ConfirmChannel, NotifyChannel, NotifyChannels, SetChannel, SetChannelAnswer,
};
pub use run_orders::{
    EndRunOrder, GivenRunAsk, GivenRunOrder, ListenRequest, RunOrderWork, RunOrdersGiven,
    TakeRunOrder,
};
pub use runs::{
    RunNoteKind, RunQuestion, RunQuestions, RunReportTaken, RunReviewAcknowledged, RunReviewEnd,
    RunReviewIdentity, RunReviewRequest, RunSettled, RunSettlementRequest, RunStepsTaken,
};
pub use slots::{
    ForceReleaseSlotRequest, HoldMode, PendingOffer, ReleaseSlotRequest, Slot, SlotAnswer,
    SlotForced, SlotHold, SlotOffer, SlotReleased, SlotTakenOver, SlotWaiter, Slots, TakeOutcome,
    TakeOverSlotRequest, TakeSlotRequest, Took,
};
pub use threads::{
    AckRecord, Acked, Deliverable, Delivered, DeliveryRecord, Inbox, InboxRequest, MarkedRead,
    Message, MessageStatus, NoSessionAtWork, PostMessage, Posted, ReadTogether, RecipientAck,
    RecipientStatus, Recipients, StartThread, Started, Thread, ThreadDetail, ThreadSummary,
    Threads, Unacked, UnreadConversations,
};
pub(crate) use threads::{ReadTogetherBody, StartThreadBody};
pub use tracker::{
    PausedToken, TokenWrites, TrackerAction, TrackerActionAnswer, TrackerActionItem,
    TrackerActionTarget, TrackerCommentRequest, TrackerLabelRequest, TrackerPass, TrackerPassStop,
    TrackerSecret, TrackerStatus, TrackerStatusAnswer, TrackerTokenAnswer, TrackerTokenCleared,
    TrackerTokenLine, TrackerTokenStatus, TrackerTokens, WrittenStatus,
};
pub use worktrees::{
    BeatWorktreesRequest, BeatenWorktree, BoardWorktreeHold, ForceReleaseWorktreeRequest,
    OwnWorktreeHold, OwnWorktreePool, ReleaseWorktreeRequest, SessionEnded, TakeWorktreeRequest,
    TookWorktree, WorktreeBeat, WorktreeForced, WorktreeOutcome, WorktreeRelease, WorktreeReleased,
    Worktrees, WorktreesBeaten,
};

/// A member of a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// The handle.
    pub handle: Handle,
    /// The name shown.
    pub display_name: DisplayName,
    /// The login elsewhere.
    pub external_login: Option<ExternalLogin>,
    /// The role.
    pub role: Role,
}

/// The caller's project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRef {
    /// Its slug.
    pub slug: ProjectSlug,
}

/// A repository a checkout's configuration may name. The one repository of a project that lists
/// none has no remote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoRef {
    /// Its id.
    pub id: RepoId,
    /// Its normalised remote.
    pub remote: Option<RemoteUrl>,
}

/// `GET /v1/version`: the server's version, the oldest client it serves and the client it
/// recommends, each when set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Versions {
    /// The server's own version.
    pub server: semver::Version,
    /// The oldest client the server serves.
    #[serde(default)]
    pub min_client: Option<semver::Version>,
    /// The client the server recommends.
    #[serde(default)]
    pub latest_client: Option<semver::Version>,
}

/// `GET /v1/me`: the caller, their project, its repositories and its settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me {
    /// The caller.
    pub member: Member,
    /// Their project.
    pub project: ProjectRef,
    /// The repositories a checkout may name.
    pub repos: Vec<RepoRef>,
    /// The settings in their normal form.
    pub settings: SettingsDocument,
}

impl Me {
    /// The settings, validated with the hot-file rule kinds this client knows.
    ///
    /// # Errors
    /// [`SettingsError`] when the settings use something this client does not know, such as a
    /// rule kind added to the server after this client was built.
    pub fn project_settings(&self) -> Result<ProjectSettings, SettingsError> {
        ProjectSettings::parse(&self.settings, &HotRuleRegistry::standard())
    }
}

/// A session of the caller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Its id.
    pub session_id: SessionId,
    /// Its machine.
    pub host: HostName,
    /// Its label.
    pub label: SessionLabel,
    /// The kind of agent it runs.
    pub agent: AgentLabel,
    /// Whether it can be woken while idle.
    pub push: bool,
    /// When it was last seen.
    #[serde(with = "time::serde::rfc3339")]
    pub last_seen: OffsetDateTime,
}

/// `POST /v1/sessions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RegisterSession {
    /// The machine.
    pub host: HostName,
    /// The label, unique per member; registering a label again keeps its id.
    pub label: SessionLabel,
    /// The kind of agent.
    pub agent: AgentLabel,
    /// Whether the session can be woken while idle.
    pub push: bool,
}

/// `POST /v1/heartbeat`'s answer: the claims the edits the heartbeat reported refreshed, the days
/// whose report it carried changed what the server kept, and the days it accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heartbeat {
    /// The items of the claims refreshed; empty when the server leaves it out.
    #[serde(default)]
    pub refreshed: Vec<ItemId>,
    /// The days.
    #[serde(default)]
    pub reported: Vec<ReportDay>,
    /// The days whose report the server read and keeps; the others are to be sent again.
    #[serde(default)]
    pub reports_accepted: Vec<ReportDay>,
}

/// How many entries a page holds when the caller names no number.
pub const PAGE_SIZE: usize = 20;

/// Which page of a list to read: `limit` entries ([`PAGE_SIZE`] when `None`) after `cursor` (from
/// the start when `None`). The limit is always sent, so the server answers a page whatever
/// version it takes the client for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PageRequest {
    /// How many entries the page holds, 1 to 100.
    #[serde(serialize_with = "page_size")]
    pub limit: Option<usize>,
    /// The cursor the page before gave.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

/// A page's limit as it is sent: the one asked for, else [`PAGE_SIZE`].
fn page_size<S: serde::Serializer>(limit: &Option<usize>, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_u64(u64::try_from(limit.unwrap_or(PAGE_SIZE)).unwrap_or(u64::MAX))
}

/// `GET /v1/status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// Live claims.
    pub live: Vec<HeldItem>,
    /// Stale claims.
    pub stale: Vec<HeldItem>,
    /// Areas the live claims hold.
    pub holds: Vec<Hold>,
    /// The live wide claims, with where each of their areas stands.
    #[serde(default)]
    pub wide: Vec<WideClaim>,
    /// The caller's ready list.
    #[serde(default)]
    pub ready: ReadyList,
    /// Every declared slot with its group's hold, queue and offer.
    #[serde(default)]
    pub slots: Vec<Slot>,
    /// The escalations the caller may read that no arbiter has acknowledged yet, newest first.
    #[serde(default)]
    pub escalations: Vec<OpenEscalation>,
    /// Since when the project's integrations have not called, once that counts as silent.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub integration_silent_since: Option<OffsetDateTime>,
    /// The overlaps between live claims and the moved bases under them.
    #[serde(default)]
    pub overlaps: Vec<OverlapInfo>,
    /// The caller's own worktree pools with a hold; empty from a server that lends none.
    #[serde(default)]
    pub worktrees: Vec<OwnWorktreePool>,
}

impl Status {
    /// The pull requests whose merges moved the base under the branch of the claim on `item`, from
    /// the overlaps of kind `main_moved` that name it: in pull request order, each once.
    pub fn moved_bases(&self, item: ItemId) -> Vec<PrRef> {
        self.overlaps
            .iter()
            .filter(|overlap| overlap.kind == OverlapKind::MainMoved)
            .filter(|overlap| overlap.items.iter().any(|party| party.id == item))
            .filter_map(|overlap| overlap.pr.clone())
            .collect::<BTreeSet<PrRef>>()
            .into_iter()
            .collect()
    }
}

/// An overlap the radar found between live claims, or a base a merge moved under one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlapInfo {
    /// Its kind.
    pub kind: OverlapKind,
    /// The items it names, each with its holder.
    pub items: Vec<OverlapParty>,
    /// The merged pull request of a moved base.
    #[serde(default)]
    pub pr: Option<PrRef>,
    /// The paths it is on.
    pub paths: BTreeSet<RepoPath>,
}

/// One item an overlap names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlapParty {
    /// The item's local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref", default)]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// The holder of its claim.
    pub holder: Handle,
}

/// An escalation that waits for an arbiter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenEscalation {
    /// What it is about.
    pub subject: EscalationSubject,
    /// How the subject reads.
    pub about: String,
    /// Who escalated; for one yw raised on its own, the member it is recorded for, who asked
    /// nothing.
    pub by: Handle,
    /// Whether yw raised it on its own, nobody having asked. A server that does not say raised
    /// none.
    #[serde(default)]
    pub raised_by_dibs: bool,
    /// The arbiters it waits for.
    pub arbiters: Vec<Handle>,
    /// Its conversation.
    pub thread_id: ThreadId,
    /// Its message, which an arbiter acknowledges.
    pub message_id: MessageId,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// What `POST /v1/feedback` is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FeedbackAbout {
    /// A refusal the agent found wrong.
    FalseRefusal {
        /// The id it was shown with.
        refusal: RefusalId,
        /// Its kind, when this machine still remembers it.
        #[serde(skip_serializing_if = "Option::is_none")]
        tally: Option<Tally>,
    },
    /// A rebase conflict the agent resolved by hand.
    Conflict {
        /// The repository.
        repo: RepoId,
        /// The file, relative to the repository's root.
        path: RelPath,
    },
}

/// `POST /v1/feedback`'s body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeedbackRequest {
    /// What it is about.
    #[serde(flatten)]
    pub about: FeedbackAbout,
    /// Why.
    pub reason: FeedbackReason,
}

/// `POST /v1/feedback`'s answer: the feedback as the server kept it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackGiven {
    /// It.
    pub feedback: Feedback,
}

/// `POST /v1/escalations`'s body: one subject and the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EscalationRequest {
    /// A work item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemId>,
    /// A slot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<SlotName>,
    /// A conversation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread: Option<ThreadId>,
    /// Why.
    pub reason: EscalationReason,
}

impl EscalationRequest {
    /// The request about `subject`.
    pub fn about(subject: EscalationSubject, reason: EscalationReason) -> Self {
        let mut request = Self {
            item: None,
            slot: None,
            thread: None,
            reason,
        };
        match subject {
            EscalationSubject::Item(item) => request.item = Some(item),
            EscalationSubject::Slot(slot) => request.slot = Some(slot),
            EscalationSubject::Thread(thread) => request.thread = Some(thread),
        }
        request
    }
}

/// An escalation sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EscalationSent {
    /// Its conversation.
    pub thread_id: ThreadId,
    /// Its message.
    pub message_id: MessageId,
    /// The arbiters it reached.
    pub arbiters: Vec<Handle>,
    /// Everyone it reached.
    pub reached: Vec<Handle>,
}

/// `POST /v1/escalations`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Escalated {
    /// The escalation.
    pub escalation: EscalationSent,
}

/// What removing a member took from them among the slots.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftSlots {
    /// The slots they held.
    pub held: Vec<SlotName>,
    /// The slots they waited for.
    pub waited: Vec<SlotName>,
    /// The slots on offer to them.
    pub offered: Vec<SlotName>,
}

/// `DELETE /v1/admin/members/{handle}`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberRemoved {
    /// The member.
    pub member: Member,
    /// When they were removed.
    #[serde(with = "time::serde::rfc3339::option")]
    pub removed_at: Option<OffsetDateTime>,
    /// The items whose claims were released.
    pub released: Vec<ItemName>,
    /// What they had among the slots.
    pub slots: LeftSlots,
    /// How many tokens were revoked.
    pub tokens_revoked: u64,
    /// How many browser sessions ended.
    pub ui_sessions_ended: u64,
}

/// `DELETE /v1/admin/threads/{id}`'s answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadDeleted {
    /// The conversation.
    pub thread_id: ThreadId,
    /// How many messages went with it.
    pub messages: u64,
}

/// An event of the project's log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Its position in the log.
    pub id: EventId,
    /// When it happened.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// `kind` and `payload`.
    #[serde(flatten)]
    pub kind: EventKind,
    /// The handle of every member the payload names, keyed by id.
    pub members: BTreeMap<MemberId, Handle>,
    /// The message a `message_posted` event announces, on the event stream only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<Message>,
}

/// `GET /v1/events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventPage {
    /// Oldest first.
    pub events: Vec<Event>,
    /// The cursor for the next page; `None` while the log is empty.
    pub next: Option<EventId>,
}

/// `POST /v1/admin/members`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewMember {
    /// The handle.
    pub handle: Handle,
    /// The name shown.
    pub display_name: DisplayName,
    /// The login elsewhere.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_login: Option<ExternalLogin>,
    /// The role.
    pub role: Role,
}

/// A member with the token just issued to them; the token is shown in this answer only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enrolled {
    /// The member.
    pub member: Member,
    /// Their new token.
    pub token: Token,
}

/// A token, named by its prefix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenInfo {
    /// Its prefix.
    pub prefix: String,
    /// The member it authenticates.
    pub member: Handle,
    /// When it was issued.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// When it was revoked.
    #[serde(with = "time::serde::rfc3339::option")]
    pub revoked_at: Option<OffsetDateTime>,
}

/// `DELETE /v1/admin/tokens/{prefix}`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenRevoked {
    /// The token.
    pub token: TokenInfo,
}

/// `PUT /v1/admin/settings`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsApplied {
    /// The settings in force, in their normal form.
    pub settings: SettingsDocument,
    /// Whether they differ from the ones before.
    pub changed: bool,
    /// What in them works otherwise than the admin may expect, one sentence each.
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_heartbeat_answer_that_leaves_out_the_refreshed_claims_names_none() {
        let answer: Heartbeat =
            serde_json::from_value(json!({"reports_accepted": ["2026-03-02"]})).unwrap();
        assert!(answer.refreshed.is_empty());
        assert_eq!(answer.reports_accepted.len(), 1);
    }

    #[test]
    fn a_value_that_breaks_its_rule_fails_the_parse() {
        let bad_handle = serde_json::from_value::<Hold>(json!({
            "area": "api:billing", "holder": "Not A Handle", "item": 1
        }));
        assert!(bad_handle.is_err());
        let bad_path = serde_json::from_value::<PathVerdict>(json!({
            "repo": "api", "path": "../escape", "verdict": "allowed"
        }));
        assert!(bad_path.is_err());
    }

    #[test]
    fn an_event_reads_its_kind_payload_and_the_handles_it_names() {
        let event: Event = serde_json::from_value(json!({
            "id": 12, "at": "2026-01-02T03:04:05Z", "kind": "message_posted",
            "payload": {"thread": 4, "message": 5, "author": 7},
            "members": {"7": "alice"}
        }))
        .unwrap();
        assert_eq!(event.id, EventId(12));
        assert_eq!(event.members[&MemberId(7)].as_str(), "alice");
        assert!(matches!(event.kind, EventKind::MessagePosted(_)));
        assert!(event.message.is_none());
    }
}
