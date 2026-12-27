//! The requests the client sends and the answers it reads, typed after the server's JSON. Every
//! answer is parsed into these types before anything else sees it: a value that breaks a rule of
//! its domain type fails the parse, and the call reports an answer it does not understand.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::area::QualifiedArea;
use yw_domain::commit::CommitSha;
use yw_domain::escalation::{EscalationReason, EscalationSubject};
use yw_domain::event::EventKind;
use yw_domain::grant::GrantDecision;
use yw_domain::handle::Handle;
use yw_domain::hot_rule::{HotRuleRegistry, Note, Recipe};
use yw_domain::ids::{
    EventId, FileId, GrantId, HoldId, ItemId, MemberId, MessageId, NoteId, SessionId, ThreadId,
};
use yw_domain::item::{
    Environment, ExternalRef, FieldChange, HoldKind, ItemStatus, LinkKind, Priority, SendingKey,
    Severity, SimilarAnswer, SourceId, SourceStatus, Stage, Title,
};
use yw_domain::member::{DisplayName, ExternalLogin, Role};
use yw_domain::message::{Body, Importance, SessionLabel, Subject};
use yw_domain::paths::{RelPath, RepoPath};
use yw_domain::project::ProjectSlug;
use yw_domain::radar::{BranchName, OverlapKind};
use yw_domain::repo::{RemoteUrl, RepoId};
use yw_domain::report::{Feedback, FeedbackReason, MachineId, RefusalId, ReportDay, Tally};
use yw_domain::review::PrRef;
use yw_domain::run::order::ItemDigest;
use yw_domain::session::{AgentLabel, CheckoutToken, HostName};
use yw_domain::settings::{ProjectSettings, SettingsDocument, SettingsError};
use yw_domain::slot::SlotName;
use yw_domain::worktree::{PoolId, WorktreeName};

use crate::token::Token;

mod files;
mod history;
mod news;
mod notes;
mod notify;
mod run_orders;
mod slots;
mod tracker;
mod worktrees;

pub use files::{Attached, FileRemoved, ItemFile, ItemFiles, NewFile};
pub use history::{HistoryEvent, NewerEvent};
pub use news::{Following, News, NewsEntry};
pub use notes::{ChangeNoteRequest, ChangedNote, ItemReaction, NoteRemoved, Reacted};
pub use notify::{
    ConfirmAnswer, ConfirmChannel, NotifyChannel, NotifyChannels, SetChannel, SetChannelAnswer,
};
pub use run_orders::{
    EndRunOrder, GivenRunAsk, GivenRunOrder, ListenRequest, RunOrderWork, RunOrdersGiven,
    TakeRunOrder,
};
pub use slots::{
    ForceReleaseSlotRequest, HoldMode, PendingOffer, ReleaseSlotRequest, Slot, SlotAnswer,
    SlotForced, SlotHold, SlotOffer, SlotReleased, SlotTakenOver, SlotWaiter, Slots, TakeOutcome,
    TakeOverSlotRequest, TakeSlotRequest, Took,
};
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

/// A work item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// Where it stands.
    pub status: ItemStatus,
    /// The repository of the project it belongs to.
    pub repo: Option<RepoId>,
    /// The repository its reference names when the project does not list it.
    pub unlisted_remote: Option<RemoteUrl>,
    /// How soon it should be done: 0 to 4, lower is sooner.
    #[serde(default)]
    pub priority: Priority,
    /// The areas the work will probably touch.
    #[serde(default)]
    pub areas_hint: BTreeSet<QualifiedArea>,
    /// The outside tracker's own state of it.
    #[serde(default)]
    pub source_status: Option<SourceStatus>,
    /// Whether the outside tracker closed it.
    #[serde(default)]
    pub closed: bool,
    /// The importer's source that lists it.
    #[serde(default)]
    pub source: Option<SourceId>,
    /// Who created it.
    pub created_by: Handle,
    /// The tracker login its issue was opened under, when it was made from an issue someone who
    /// is no member opened; its creator is then the project's tracker reader.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracker_author: Option<String>,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// An item another answer mentions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemName {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// The tracker's page for it.
    #[serde(default)]
    pub link: Option<String>,
}

impl ItemName {
    /// How the item is named to a person: its reference, or `#<id>` for a local item.
    pub fn label(&self) -> String {
        self.external_ref
            .as_ref()
            .map_or_else(|| format!("#{}", self.id), ToString::to_string)
    }
}

/// An item of the ready list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadyItem {
    /// The item.
    pub item: Item,
    /// The tracker's page for it.
    #[serde(default)]
    pub link: Option<String>,
    /// The member whose claim on it went stale.
    #[serde(default)]
    pub stale_holder: Option<Handle>,
}

/// Why an open item is not ready, tagged by `reason`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum NotReady {
    /// A member's live claim holds it.
    Claimed {
        /// The holder.
        holder: Handle,
    },
    /// It is held until something happens or someone decides.
    Held {
        /// What each hold says, in the order they were set.
        holds: Vec<String>,
    },
    /// Items it waits for are neither done nor closed.
    BlockedBy {
        /// Those items.
        items: Vec<ItemName>,
    },
    /// An area of its hint is held by another member's live claim.
    AreaHeld {
        /// The area.
        area: QualifiedArea,
        /// The holder.
        holder: Handle,
        /// The holder's item.
        item: ItemName,
    },
    /// A reason this client does not know yet.
    #[serde(other)]
    Other,
}

/// An open item left out of the ready list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExcludedItem {
    /// The item.
    pub item: Item,
    /// The tracker's page for it.
    #[serde(default)]
    pub link: Option<String>,
    /// Why it is not ready.
    pub reasons: Vec<NotReady>,
}

/// `GET /v1/ready`: a page of the ready list and the open items left out of it among its items.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadyList {
    /// The items the caller can pick up, soonest first.
    pub ready: Vec<ReadyItem>,
    /// The open items that are not ready.
    pub excluded: Vec<ExcludedItem>,
    /// How many of the last open items that are not ready the page left out to fit its limit.
    #[serde(default)]
    pub excluded_left_out: usize,
    /// The cursor of the next page; `None` on the last one.
    #[serde(default)]
    pub next: Option<String>,
    /// Whether the page holds fewer ready items than were asked for, to fit its limit.
    #[serde(default)]
    pub shrunk: bool,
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

/// `POST /v1/items/{id}/dependencies`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AddDependency {
    /// The item it waits for.
    pub blocked_by: ItemId,
}

/// The answer of adding or removing a dependency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyChange {
    /// The item that waits.
    pub item: Item,
    /// The item it waits for.
    pub blocked_by: Item,
    /// Whether the call changed the work graph.
    pub changed: bool,
}

/// The filters of `GET /v1/items`; every one given must match.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ItemFilter {
    /// Only items in this state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ItemStatus>,
    /// Only items this member holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holder: Option<Handle>,
    /// Only the item with this reference.
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub external_ref: Option<ExternalRef>,
}

/// `GET /v1/items`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Items {
    /// The items.
    pub items: Vec<Item>,
}

/// The filters and the page of `GET /v1/items` read page by page; every filter given must match.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ItemsQuery {
    /// Only items in this claim state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ItemStatus>,
    /// Only items at one of these stages, comma-separated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    /// Only items this member holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holder: Option<Handle>,
    /// Only items whose issue is published in the project's tracker (`true`), or only the others.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published: Option<bool>,
    /// Only items that are part of this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<ItemId>,
    /// The page.
    #[serde(flatten)]
    pub page: PageRequest,
}

/// An item as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedItem {
    /// The item.
    #[serde(flatten)]
    pub item: Item,
    /// How far its work got.
    pub stage: Stage,
    /// How severe the problem is.
    pub severity: Option<Severity>,
    /// Its module.
    pub module: Option<String>,
    /// Where its symptom was reported.
    pub environment: Option<String>,
    /// The kind of work it is.
    pub work_type: Option<String>,
    /// What each of its holds says.
    pub holds: Vec<String>,
    /// The tracker's page for it.
    pub link: Option<String>,
    /// The item it is part of.
    #[serde(default)]
    pub parent: Option<ItemId>,
}

/// A page of `GET /v1/items`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemsPage {
    /// The items, in queue order.
    pub items: Vec<ListedItem>,
    /// The cursor of the next page; `None` on the last one.
    pub next: Option<String>,
    /// Whether the page holds fewer items than were asked for, to fit its limit.
    pub shrunk: bool,
}

/// `POST /v1/items`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewItem {
    /// Its reference; a local item has none.
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// What it is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// How severe the problem is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    /// Its module, one the project's settings list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    /// Where its symptom was reported, one the project's settings list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// The kind of work it is, one the project's settings list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_type: Option<String>,
    /// How soon it should be done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// The listed repository it belongs to: an id (`api`) or a remote's path (`acme/api`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// The item it is part of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<ItemId>,
    /// Whether to publish it in the tracker at once.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub publish: bool,
    /// How it relates to each open item found similar to it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<SimilarAnswerRequest>,
}

impl NewItem {
    /// An item with this reference and title and nothing else said of it.
    pub fn new(external_ref: Option<ExternalRef>, title: Title) -> Self {
        Self {
            external_ref,
            title,
            summary: None,
            severity: None,
            module: None,
            environment: None,
            work_type: None,
            priority: None,
            repo: None,
            parent: None,
            publish: false,
            answers: Vec::new(),
        }
    }
}

/// How a new item relates to one open item found similar to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SimilarAnswerRequest {
    /// The open item.
    pub item: ItemId,
    /// `same`, `follow_up`, `sibling`, `twin` or `differs`.
    pub kind: SimilarAnswer,
}

/// What a creation did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreateOutcome {
    /// It created the item.
    Created,
    /// Its reference already named an item, which it answers.
    Existing,
    /// An open item was answered the same work; it answers that item and created nothing.
    Same,
}

/// `POST /v1/items`'s answer: the item, and whether this call created it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatedItem {
    /// The item.
    pub item: Item,
    /// `false` when the reference already named it.
    pub created: bool,
    /// What the creation did; absent from a server that does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<CreateOutcome>,
    /// The item it is part of. One that was found keeps what it was part of, whatever was asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ItemId>,
    /// The issue the creation published the item in, or pending; absent when it published none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<Issue>,
}

/// An item's issue in the project's tracker, as an answer names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Issue {
    /// The issue.
    Opened {
        /// Its reference, which the item carries.
        #[serde(rename = "ref")]
        reference: ExternalRef,
        /// Its number.
        #[serde(default)]
        number: Option<u64>,
    },
    /// Its opening is under way; the issue follows.
    Pending(IssuePending),
}

/// The word an issue under way is answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssuePending {
    /// `pending`.
    Pending,
}

/// What publishing an item did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PublishOutcome {
    /// It opened the item's issue.
    Opened,
    /// The item had its issue.
    Existing,
    /// Another request opens it; it follows.
    Pending,
}

/// `POST /v1/items/{id}/publish`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Published {
    /// The item as it is now.
    pub item: Item,
    /// Its issue.
    pub issue: Issue,
    /// What publishing it did.
    pub outcome: PublishOutcome,
}

/// An open item similar to a new one, which a creation waits for an answer about, or an item a
/// search found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundItem {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// What it is about; empty for nothing.
    #[serde(default)]
    pub summary: String,
    /// Where it stands.
    pub status: ItemStatus,
    /// How far its work got.
    pub stage: Stage,
}

/// `GET /v1/search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchRequest {
    /// The words to look for.
    pub q: String,
    /// How many items to answer, 1 to 10.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

/// `GET /v1/search`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchFound {
    /// The items found, best match first.
    pub items: Vec<FoundItem>,
    /// `on` when they were matched by meaning as well as by words, `off` when the server has no
    /// model.
    pub meaning: String,
    /// Whether the answer holds fewer items than were found, to fit its limit.
    #[serde(default)]
    pub shrunk: bool,
}

/// A closed item similar to a claimed one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimilarClosed {
    /// The item.
    pub item: ItemName,
    /// The pull requests its work was reported in.
    #[serde(default)]
    pub pull_requests: Vec<ItemPullRequest>,
}

/// A claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    /// The item held.
    pub item: ItemId,
    /// The member holding it.
    pub holder: Handle,
    /// The session that took or last renewed it.
    pub session_id: SessionId,
    /// The run that owns the claim, if it uses a managed worktree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// That session's machine.
    pub host: HostName,
    /// The areas it declared.
    pub areas: BTreeSet<QualifiedArea>,
    /// For a wide claim, the areas it names and holds none of, and why.
    #[serde(default)]
    pub wide: Option<WideScope>,
    /// When it was first claimed.
    #[serde(with = "time::serde::rfc3339")]
    pub claimed_at: OffsetDateTime,
    /// When it was last claimed again.
    #[serde(with = "time::serde::rfc3339")]
    pub renewed_at: OffsetDateTime,
    /// The last sign of life.
    #[serde(with = "time::serde::rfc3339")]
    pub last_seen: OffsetDateTime,
    /// Whether its holder works on it or it waits in review.
    #[serde(default)]
    pub state: WorkState,
    /// While it is in review, the pull requests it recorded.
    #[serde(default)]
    pub review: Option<ReviewInfo>,
    /// The branch its work is on in each repository, by repository id.
    #[serde(default)]
    pub branches: BTreeMap<RepoId, BranchName>,
    /// Where each of those branches was learned from, by repository id; a server that does not
    /// say gives none.
    #[serde(default)]
    pub branch_sources: BTreeMap<RepoId, BranchSource>,
    /// Whether its work is a feature or debt work.
    #[serde(default)]
    pub kind: ClaimKind,
    /// The areas it waits for another member's debt claim to hand over.
    #[serde(default)]
    pub pending: BTreeMap<QualifiedArea, PendingArea>,
}

impl Claim {
    /// Whether the claim waits in review.
    pub fn in_review(&self) -> bool {
        self.state == WorkState::InReview
    }
}

/// Identity required when releasing work owned by one exact session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedClaim {
    /// The session that last took the claim.
    pub session_id: SessionId,
    /// When the claim began.
    #[serde(with = "time::serde::rfc3339")]
    pub claimed_at: OffsetDateTime,
}

/// What a claim's work is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimKind {
    /// A feature: it may take an area from debt work.
    #[default]
    Feature,
    /// Debt work only: it gives its areas up to a feature that needs them.
    Debt,
    /// A kind this client does not know yet.
    #[serde(other)]
    Other,
}

/// Where a claim's branch in a repository was learned from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchSource {
    /// The head branch of a pull request the claim recorded.
    PullRequest,
    /// The branch of a pool worktree held for the claim's item.
    Worktree,
    /// A branch the claim named when it was taken or renewed.
    Named,
    /// The branch of the checkout the claim's session works in.
    Checkout,
    /// A source this client does not know yet.
    #[serde(other)]
    Other,
}

impl BranchSource {
    /// How a person is told where the branch came from: `from its pull request`, `from its
    /// worktree`, `named` or `from the checkout`; nothing for a source this client does not know.
    pub const fn words(self) -> Option<&'static str> {
        match self {
            Self::PullRequest => Some("from its pull request"),
            Self::Worktree => Some("from its worktree"),
            Self::Named => Some("named"),
            Self::Checkout => Some("from the checkout"),
            Self::Other => None,
        }
    }
}

/// An area a claim waits for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingArea {
    /// The item of the debt claim it waits for.
    pub from: ItemId,
    /// When that claim's holder was asked to hand it over.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub asked_at: Option<OffsetDateTime>,
    /// When the unanswered request went to the arbiters.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub escalated_at: Option<OffsetDateTime>,
}

/// Where a claim's work stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkState {
    /// Its holder works on it.
    #[default]
    Working,
    /// Its work waits in pull requests.
    InReview,
    /// A state this client does not know yet.
    #[serde(other)]
    Other,
}

/// The review of a claim in review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewInfo {
    /// The pull requests it recorded, in order.
    pub prs: BTreeSet<PrRef>,
    /// Since when it is in review.
    #[serde(with = "time::serde::rfc3339")]
    pub since: OffsetDateTime,
    /// Whether more pull requests of the item follow these.
    pub more: bool,
}

/// `POST /v1/items/{id}/review`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReviewRequest {
    /// The pull request to record.
    pub pr: PrRef,
    /// Whether more pull requests of the item follow this one.
    pub more: bool,
    /// The pull request's head branch, recorded as the claim's branch in its repository; without
    /// it, the server takes the head another claim learned from the pull request, or else the one
    /// it read from the tracker while the pull request is open, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<BranchName>,
}

/// `POST /v1/items/{id}/review/drop`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DropPrRequest {
    /// The pull request recorded by mistake.
    pub pr: PrRef,
}

/// The answer to a review request: the claim in review and its item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reviewed {
    /// The claim.
    pub claim: Claim,
    /// The item.
    pub item: ItemName,
}

/// The original claim and verified pull request of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunReviewIdentity {
    /// The exact pull request used for review.
    pub pr: PrRef,
    /// The claim's start time, unchanged by renewal.
    #[serde(with = "time::serde::rfc3339")]
    pub claimed_at: OffsetDateTime,
}

/// Records the pull request on the original claim, or confirms a historical handoff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunReviewRequest {
    /// The claim and pull request.
    #[serde(flatten)]
    pub identity: RunReviewIdentity,
    /// The expected managed owner of the primary claim. A borrowed claim has no managed owner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// Its verified head branch.
    pub head: BranchName,
}

/// An observed end of the run's verified pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RunReviewEnd {
    /// The pull request merged into the observed base, with automated check evidence.
    Merged {
        /// The branch it merged into.
        base: BranchName,
        /// When the forge says the pull request merged.
        #[serde(with = "time::serde::rfc3339")]
        merged_at: OffsetDateTime,
        /// The local check evidence.
        evidence: String,
    },
    /// The pull request closed without a merge.
    Closed,
}

/// Applies the run's observed end to the original claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunSettlementRequest {
    /// The claim and pull request.
    #[serde(flatten)]
    pub identity: RunReviewIdentity,
    /// The observed end.
    #[serde(flatten)]
    pub end: RunReviewEnd,
}

/// The claim's pull request is recorded or has an authoritative end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct RunReviewAcknowledged {
    /// Whether the original handoff was confirmed.
    pub acknowledged: bool,
}

/// The outcome of a conditional settlement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct RunSettled {
    /// Whether this merge completed the item.
    pub completed: bool,
}

/// The scope of a wide claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WideScope {
    /// The areas it names.
    pub areas: BTreeSet<QualifiedArea>,
    /// Why.
    pub reason: String,
}

/// `GET /v1/items/{id}`: an item and its claim, live or stale, and its context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemDetail {
    /// The item.
    pub item: Item,
    /// Its claim.
    pub claim: Option<Claim>,
    /// The digest of what it says to do, which the order of a run names too. `None` from a server
    /// that takes no such orders. It is for yw alone, so it is not among what yw prints.
    #[serde(default, skip_serializing)]
    pub digest: Option<ItemDigest>,
    /// What an agent reads to work on it; `None` from a server older than the item's context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<ItemContext>,
}

/// An item as an agent reads it to work on it, within the size of one answer: each list says how
/// many of its entries the answer left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemContext {
    /// How far its work got.
    pub stage: Stage,
    /// How severe the problem is.
    pub severity: Option<Severity>,
    /// Its module.
    pub module: Option<String>,
    /// Where its symptom was reported.
    pub environment: Option<String>,
    /// The kind of work it is.
    pub work_type: Option<String>,
    /// What it is about; empty when nobody wrote it.
    pub summary: String,
    /// The tracker's page for it.
    pub link: Option<String>,
    /// Why it is not ready.
    pub holds: Vec<ItemHold>,
    /// How many holds the answer left out.
    pub holds_left_out: usize,
    /// Its pull requests and their state.
    pub pull_requests: Vec<ItemPullRequest>,
    /// How many of its first pull requests the answer left out.
    pub pull_requests_left_out: usize,
    /// The item it is part of.
    #[serde(default)]
    pub parent: Option<RelatedItem>,
    /// How many of its subtasks are done, of all of them, shown or not; `None` when there is none
    /// to count.
    #[serde(default)]
    pub subtask_count: Option<SubtaskCount>,
    /// What is part of it, in queue order.
    #[serde(default)]
    pub subtasks: Vec<RelatedItem>,
    /// How many of the last subtasks the answer left out.
    #[serde(default)]
    pub subtasks_left_out: usize,
    /// What it is blocked by, finished items among them.
    #[serde(default)]
    pub waits_for: Vec<RelatedItem>,
    /// How many of those the answer left out.
    #[serde(default)]
    pub waits_for_left_out: usize,
    /// What is blocked by it.
    #[serde(default)]
    pub holds_back: Vec<RelatedItem>,
    /// How many of those the answer left out.
    #[serde(default)]
    pub holds_back_left_out: usize,
    /// Its links to other items.
    pub links: Vec<ItemLink>,
    /// How many links the answer left out.
    pub links_left_out: usize,
    /// What its claim's branches change.
    pub footprints: Vec<ItemFootprint>,
    /// How many footprints the answer left out.
    pub footprints_left_out: usize,
    /// The files attached to the item itself, in the order they were attached.
    #[serde(default)]
    pub files: Vec<ItemFile>,
    /// How many of those the answer left out.
    #[serde(default)]
    pub files_left_out: usize,
    /// The start of each piece of evidence given on it, oldest first.
    pub evidence: Vec<ItemEvidence>,
    /// How many of the oldest pieces of evidence the answer left out.
    pub evidence_left_out: usize,
    /// Its newest notes, newest first.
    pub notes: Vec<ItemNote>,
    /// How many older notes the answer left out.
    pub notes_left_out: usize,
}

/// A hold of an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemHold {
    /// Its id, which lifting it names.
    pub id: HoldId,
    /// What it waits for: `kind` and that kind's fields.
    #[serde(flatten)]
    pub kind: HoldKind,
    /// What it says.
    pub text: String,
    /// When it was set.
    #[serde(with = "time::serde::rfc3339")]
    pub set_at: OffsetDateTime,
}

/// A pull request of an item and its state: `open`, `merged` or `closed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemPullRequest {
    /// The pull request.
    pub pr: PrRef,
    /// Its state as last reported.
    pub state: String,
    /// The commit it was merged as, once the tracker said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_commit: Option<String>,
    /// The environments that commit reached, by name; empty when none did.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deployed_to: Vec<String>,
}

/// An item another one is part of, waits for or holds back, in short.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelatedItem {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// Its claim state.
    pub status: ItemStatus,
    /// Whether the outside tracker closed it.
    #[serde(default)]
    pub closed: bool,
}

/// How far the subtasks of an item got: the dropped ones are not counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubtaskCount {
    /// Those done, or closed by their tracker.
    pub done: usize,
    /// All of them but the dropped ones.
    pub of: usize,
}

/// A link between two items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemLink {
    /// The item it was recorded on.
    pub from: ItemId,
    /// The item it points to.
    pub to: ItemId,
    /// How they relate.
    pub kind: LinkKind,
    /// When it was recorded.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// What a branch of an item's claim changes, counted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemFootprint {
    /// The repository.
    pub repo: RepoId,
    /// The branch.
    pub branch: BranchName,
    /// How many paths it changes.
    pub path_count: usize,
    /// Whether the forge gave fewer paths than the branch changes.
    pub truncated: bool,
}

/// The start of a piece of evidence and its whole size.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemEvidence {
    /// Who gave it.
    pub by: Handle,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// Its first bytes.
    pub head: String,
    /// Its whole size in bytes.
    pub size: usize,
}

/// A note of an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemNote {
    /// Its id.
    pub id: NoteId,
    /// Who wrote it.
    pub author: Handle,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// What it says.
    pub text: String,
    /// Whether it is also posted on the item's issue in the tracker.
    pub published: bool,
    /// The tracker login it was written under, when its writer there is no member; its author is
    /// then the project's tracker reader.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracker_author: Option<String>,
    /// When its author last changed it.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub edited_at: Option<OffsetDateTime>,
    /// The reactions to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<ItemReaction>,
    /// The files attached to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<ItemFile>,
}

/// `PATCH /v1/items/{id}`: the fields to change, and why. A field left `None` is not touched; a
/// listed field given as `Some(None)` loses its value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct EditRequest {
    /// The title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<Title>,
    /// The priority.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// The severity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<Option<Severity>>,
    /// The module.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<Option<String>>,
    /// The environment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<Option<String>>,
    /// The work type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_type: Option<Option<String>>,
    /// The summary; an empty one takes it away.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// The item it is part of; `Some(None)` takes it out of what it is part of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<Option<ItemId>>,
    /// Why.
    pub reason: String,
}

/// An item's fields after an edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditedFields {
    /// Its local id.
    pub id: ItemId,
    /// Its title.
    pub title: Title,
    /// Its priority.
    pub priority: Priority,
    /// How far its work got.
    pub stage: Stage,
    /// How severe the problem is.
    pub severity: Option<Severity>,
    /// Its module.
    pub module: Option<String>,
    /// Where its symptom was reported.
    pub environment: Option<String>,
    /// The kind of work it is.
    pub work_type: Option<String>,
    /// What it is about.
    pub summary: String,
    /// The item it is part of.
    #[serde(default)]
    pub parent: Option<ItemId>,
}

/// The answer of `PATCH /v1/items/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edited {
    /// The item's fields now.
    pub item: EditedFields,
    /// Each field that changed, with its value before and after.
    pub changes: Vec<FieldChange>,
}

/// `POST /v1/items/{id}/move`: one place, and why.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct MoveRequest {
    /// Just before this item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<ItemId>,
    /// Just after this item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<ItemId>,
    /// Before every item.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub top: bool,
    /// After every item.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bottom: bool,
    /// Why.
    pub reason: String,
}

/// The answer of a move.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    /// The item.
    pub item: ItemId,
    /// Whether its place changed.
    pub moved: bool,
}

/// `POST /v1/items/{id}/holds`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HoldRequest {
    /// What it waits for.
    pub until: HoldUntil,
    /// What it says.
    pub text: String,
    /// The key of this sending: the same one sent again answers the hold it made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<SendingKey>,
}

/// What a hold asked for waits for, tagged by `kind`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HoldUntil {
    /// Another item reaching a point: `done` (a dependency), `merged` or
    /// `deployed:<environment>`.
    UntilItem {
        /// The item waited for.
        item: ItemId,
        /// How far its work gets.
        reaches: String,
    },
    /// A commit of a repository deployed to an environment.
    UntilCommit {
        /// The repository.
        repo: RepoId,
        /// The commit.
        commit: CommitSha,
        /// The environment.
        environment: Environment,
    },
    /// A person's decision.
    NeedsPerson {},
}

/// The answer of a hold: the hold, or the dependency waiting until another item is done means.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "recorded", rename_all = "snake_case")]
pub enum HoldRecorded {
    /// The item holds a hold.
    Hold {
        /// The hold.
        hold: ItemHold,
        /// Whether it was made before, under the key the request gave.
        existing: bool,
    },
    /// The item is blocked by the other.
    Dependency {
        /// The change of the work graph.
        dependency: Box<DependencyChange>,
    },
}

/// The answer of lifting a hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lifted {
    /// The item.
    pub item: ItemId,
    /// The hold lifted.
    pub hold: HoldId,
}

/// `POST /v1/items/{id}/notes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoteRequest {
    /// What it says.
    pub text: String,
    /// Whether it is also meant for the item's issue in the tracker.
    pub publish: bool,
    /// The files it shows, sent before as drafts of its author's.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileId>,
    /// The key of this sending: the same one sent again answers the note it made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<SendingKey>,
}

/// A durable question note or its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunNoteKind {
    /// What the run asked.
    Question,
    /// The member's response.
    Answer,
}

/// What the server did with a report of where a run stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct RunReportTaken {
    /// The number of the report it keeps now.
    pub seq: u64,
    /// Whether that is the one just sent.
    pub taken: bool,
}

/// How far the server took a run's steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct RunStepsTaken {
    /// The number of the last one it took; the next goes on from it.
    pub after: u64,
    /// Whether it takes no more of this run.
    pub full: bool,
}

/// Questions the signed-in member can answer.
#[derive(Debug, Clone, Deserialize)]
pub struct RunQuestions {
    /// Questions with a recorded answer included when one is available.
    pub questions: Vec<RunQuestion>,
}

/// A question and its answer for one turn of a local run.
#[derive(Debug, Clone, Deserialize)]
pub struct RunQuestion {
    /// The work item the question belongs to.
    pub item: ItemId,
    /// The local run's key.
    pub run: String,
    /// The question's one-based turn.
    pub turn: u32,
    /// The numbered questions the run asked in this turn.
    pub question: String,
    /// The member's raw reply without the note's heading.
    pub answer: Option<String>,
}

/// A note as its route answers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeNote {
    /// Its id.
    pub id: NoteId,
    /// When it was written.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// What it says.
    pub text: String,
    /// Whether it is also meant for the item's issue in the tracker.
    pub published: bool,
    /// When its author last changed it.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub edited_at: Option<OffsetDateTime>,
}

/// The answer of adding a note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Noted {
    /// The note.
    pub note: MadeNote,
    /// Whether it was made before, under the key the request gave.
    pub existing: bool,
}

/// `POST /v1/items/{id}/stage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StageRequest {
    /// The stage to move to.
    pub stage: Stage,
    /// Why.
    pub reason: String,
    /// Only from one of these stages; the item stays where it is otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only_from: Option<Vec<Stage>>,
}

/// The answer of a stage move; `from` and `to` are the same when the item stayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Staged {
    /// The item.
    pub item: ItemId,
    /// The stage it was at.
    pub from: Stage,
    /// The stage it is at.
    pub to: Stage,
}

/// The reason of a change that takes nothing else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReasonRequest {
    /// Why.
    pub reason: String,
}

/// The answer naming the item a change was made to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dropped {
    /// The item.
    pub item: ItemId,
}

/// A body carrying evidence: of `POST /v1/items/{id}/done`, which may be sent without it, and of
/// `POST /v1/items/{id}/evidence`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EvidenceRequest {
    /// The evidence.
    pub evidence: String,
}

/// What finishing an item with evidence did: completed the caller's claim, or gave the evidence
/// to the item done already. Written as the answer of the call that did it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Finished {
    /// The claim was completed.
    Completed(Box<Ended>),
    /// The item was done already and took the evidence.
    EvidenceGiven(EvidenceGiven),
}

/// The answer of giving evidence to a completed item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceGiven {
    /// The item.
    pub item: ItemId,
    /// Whether the evidence was new to it.
    pub recorded: bool,
}

/// `POST /v1/items/{id}/links`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LinkRequest {
    /// The item linked to.
    pub to: ItemId,
    /// How they relate.
    pub kind: LinkKind,
}

/// The answer of a link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Linked {
    /// The link.
    pub link: ItemLink,
    /// The item a `same` link dropped.
    pub dropped: Option<ItemId>,
    /// Whether the two were linked so already.
    pub existing: bool,
}

/// `DELETE /v1/items/{id}/links`: the link to take back, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnlinkRequest {
    /// The other item.
    pub to: ItemId,
    /// How they relate.
    pub kind: LinkKind,
    /// Why it is taken back.
    pub reason: String,
}

/// The answer of taking a link back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unlinked {
    /// Whether there was such a link.
    pub removed: bool,
}

/// A page of `GET /v1/items/{id}/history`, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct History {
    /// The events.
    pub events: Vec<HistoryEvent>,
    /// The cursor of the page of older events; `None` when there are none.
    pub next: Option<String>,
    /// Whether the page holds fewer events than were asked for, to fit its limit.
    pub shrunk: bool,
}

/// `POST /v1/items/{id}/claim`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ClaimRequest {
    /// The session taking it.
    pub session_id: SessionId,
    /// The areas, as a person names them: `repo:area`, or a name one repository declares.
    pub areas: Vec<String>,
    /// For a wide claim, the areas it names and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wide: Option<WideRequest>,
    /// The kind of a new claim; the server makes it a feature when this is absent, and a renewal
    /// keeps the kind it has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<ClaimKind>,
    /// The branch the claim's work is on, by repository as a person names it: its id (`api`) or
    /// its remote's path (`acme/api`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub branches: BTreeMap<String, BranchName>,
}

/// The `wide` part of a claim: the areas to announce a change over, holding none of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WideRequest {
    /// The areas, named like [`ClaimRequest::areas`].
    pub areas: Vec<String>,
    /// Why, as the holders read it: 1 to 300 characters.
    pub reason: String,
}

/// An announcement a wide claim sent to a holder of its areas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Announcement {
    /// The holder asked.
    pub to: Handle,
    /// The areas of theirs it asks about.
    pub areas: BTreeSet<QualifiedArea>,
    /// Its message, which the holder acknowledges.
    pub message_id: MessageId,
    /// Its thread.
    pub thread_id: ThreadId,
    /// Why yw acknowledged it on the holder's behalf as it was sent, by its code, kept as the
    /// server sends it so that a reason this client does not know yet still reads; `None` while it
    /// waits for the holder, and from a server that does not say.
    #[serde(default)]
    pub acked_by_dibs: Option<String>,
}

impl Announcement {
    /// Why yw acknowledged the announcement on the holder's behalf, when it did and this client
    /// knows the code (see [`decided_by`]).
    pub fn yw_ack(&self) -> Option<GrantDecision> {
        decided_by(self.acked_by_dibs.as_deref())
    }
}

/// An area a claim holds that another member's live wide claim names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsideWide {
    /// The area.
    pub area: QualifiedArea,
    /// The wide claim's member.
    pub holder: Handle,
    /// The wide claim's item.
    pub item: ItemName,
    /// The announcement asking the caller about the area, when one waits for them.
    #[serde(default)]
    pub message_id: Option<MessageId>,
}

/// Whether a claim was new or renewed the caller's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimOutcome {
    /// A first claim.
    New,
    /// The caller already held the item.
    Renewed,
}

/// `POST /v1/items/{id}/claim`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claimed {
    /// New or renewed.
    pub outcome: ClaimOutcome,
    /// The claim.
    pub claim: Claim,
    /// Areas a renewal no longer holds.
    pub dropped_areas: BTreeSet<QualifiedArea>,
    /// What the claimed item waits for that is neither done nor closed.
    #[serde(default)]
    pub blocked_by: Vec<ItemName>,
    /// The item claimed.
    #[serde(default)]
    pub item: Option<ItemName>,
    /// For a wide claim, the announcements it sent.
    #[serde(default)]
    pub announced: Vec<Announcement>,
    /// The areas the claim holds that other members' live wide claims name.
    #[serde(default)]
    pub inside_wide: Vec<InsideWide>,
    /// The areas the claim waits for another member's debt claim to hand over.
    #[serde(default)]
    pub pending: Vec<PendingNote>,
    /// Done or dropped items similar to the claimed one, most similar first.
    #[serde(default)]
    pub similar_closed: Vec<SimilarClosed>,
    /// The issue the claim published the item in, or pending; absent when it published none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<Issue>,
}

/// An area a claim waits for, with the debt claim that holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingNote {
    /// The area.
    pub area: QualifiedArea,
    /// The debt claim's holder.
    pub holder: Handle,
    /// The debt claim's item.
    pub item: ItemName,
    /// Whether the holder was asked to hand it over; not while their claim is in review.
    pub asked: bool,
}

/// `POST /v1/items/{id}/claim/narrow`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NarrowRequest {
    /// The areas to give up, as a person names them.
    pub areas: Vec<String>,
}

/// An area a narrowing handed over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandedOver {
    /// The area.
    pub area: QualifiedArea,
    /// The item of the claim that holds it now.
    pub to: ItemName,
    /// That claim's holder.
    pub holder: Handle,
}

/// `POST /v1/items/{id}/claim/narrow`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Narrowed {
    /// The claim as it stands now.
    pub claim: Claim,
    /// The item.
    pub item: ItemName,
    /// The areas it gave up.
    pub areas: BTreeSet<QualifiedArea>,
    /// The areas given up that another claim waited for, each with where it went.
    #[serde(default)]
    pub handed_over: Vec<HandedOver>,
}

/// `POST /v1/items/{id}/takeover`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TakeOverRequest {
    /// The session taking it.
    pub session_id: SessionId,
    /// Why, sent to the previous holder. Left out, a yw server from 0.1.11 on writes the standing
    /// reason, which says how long the claim showed no sign of work; an older server refuses the
    /// request with `invalid_request` naming `reason`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<Body>,
    /// The areas.
    pub areas: Vec<String>,
    /// The new claim's kind; the server carries on the previous claim's kind when this is absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<ClaimKind>,
}

/// `POST /v1/items/{id}/takeover`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakenOver {
    /// The new claim.
    pub claim: Claim,
    /// Who held it.
    pub previous_holder: Handle,
    /// Areas the new claim does not hold.
    pub dropped_areas: BTreeSet<QualifiedArea>,
    /// The thread that told the previous holder the reason.
    pub thread_id: ThreadId,
    /// The item taken over.
    #[serde(default)]
    pub item: Option<ItemName>,
    /// The announcements the carried-on wide scope sent, in the caller's name.
    #[serde(default)]
    pub announced: Vec<Announcement>,
}

/// The answer of a release, a completion or a forced release: the claim that ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    /// The claim.
    pub claim: Claim,
    /// The item it was on.
    #[serde(default)]
    pub item: Option<ItemName>,
}

/// An item with its claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldItem {
    /// The item.
    pub item: Item,
    /// Its claim.
    pub claim: Claim,
}

/// An area held by a member's live claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hold {
    /// The area.
    pub area: QualifiedArea,
    /// The member.
    pub holder: Handle,
    /// The item of the claim.
    pub item: ItemId,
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

/// A live wide claim, its item, and where each area it names stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WideClaim {
    /// The item.
    pub item: Item,
    /// The claim.
    pub claim: Claim,
    /// Its areas, in area order.
    pub areas: Vec<WideArea>,
}

/// Where one area of a wide claim stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WideArea {
    /// The area.
    pub area: QualifiedArea,
    /// `free`, `granted` or `waiting`.
    pub state: WideAreaState,
    /// The other member holding it, when one does.
    #[serde(default)]
    pub holder: Option<Handle>,
    /// That member's item.
    #[serde(default)]
    pub item: Option<ItemId>,
}

/// Where an area of a wide claim stands for its member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WideAreaState {
    /// Nobody else holds it; the wide claim's member may edit there.
    Free,
    /// Its holder acknowledged the announcement or granted the edits.
    Granted,
    /// Its holder has not acknowledged yet.
    Waiting,
    /// A state this client does not know yet.
    #[serde(other)]
    Other,
}

/// `POST /v1/edit-check`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EditCheckRequest {
    /// The caller's session.
    pub session_id: SessionId,
    /// The repository every path lies in.
    pub repo: RepoId,
    /// The paths, relative to that repository's root.
    pub paths: Vec<RelPath>,
    /// Whether the edits are being made, so what the check plans is recorded.
    pub reserve: bool,
    /// The checkout the edits are made in, which a check that reserves reports; none from a
    /// machine without an id, and none for a check that only asks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkout: Option<CheckoutToken>,
    /// The branch the checkout is on; none on a detached head.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<BranchName>,
    /// The worktree of the caller's pool the edits are made in, when the checkout is one; none
    /// for a check that only asks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<InWorktree>,
}

/// A worktree of one of the caller's pools, named as a take names its pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InWorktree {
    /// The machine the pool lives on.
    pub machine: MachineId,
    /// The pool, on that machine.
    pub pool: PoolId,
    /// The worktree's name.
    pub name: WorktreeName,
}

/// The checkout a request comes from and the branch it is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OnBranch {
    /// The repository.
    pub repo: RepoId,
    /// The branch.
    pub branch: BranchName,
}

/// `POST /v1/edit-check`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditCheck {
    /// One verdict per path, in the order asked.
    pub verdicts: Vec<PathVerdict>,
}

/// The verdict on one path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathVerdict {
    /// The path's repository.
    pub repo: RepoId,
    /// The path inside it.
    pub path: RelPath,
    /// The verdict.
    #[serde(flatten)]
    pub verdict: Verdict,
}

/// The name of a hot-file rule's kind (`warn-shared`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RuleKind(pub String);

/// Another member's live claim that edited the same file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Toucher {
    /// The member.
    pub holder: Handle,
    /// The claim's item.
    pub item: ItemId,
    /// That item's reference, when it has one.
    #[serde(default)]
    pub item_ref: Option<ExternalRef>,
}

impl Toucher {
    /// How the item is named to a person: its reference, or `#<id>` for a local item.
    pub fn item_label(&self) -> String {
        self.item_ref
            .as_ref()
            .map_or_else(|| format!("#{}", self.item), ToString::to_string)
    }
}

/// The way on from a held path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeldReason {
    /// The holder's claim is in review: the area is free once its pull requests merge.
    InReview,
    /// Message the holder or ask for a grant.
    AskHolder,
    /// The caller's wide claim names the area: wait for the holder to acknowledge its
    /// announcement.
    AwaitingAck,
    /// The caller's claim waits for the holder's debt claim to hand the area over.
    AwaitingHandover,
    /// The holder's claim is debt work: declaring the area on the caller's feature claim asks for
    /// it.
    AskHandover,
    /// A way this client does not know yet.
    #[serde(other)]
    Other,
}

/// A verdict, tagged by `verdict`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Verdict {
    /// The member may edit.
    Allowed,
    /// The member may edit; a hot-file rule has something to say.
    AllowedWithNote {
        /// The rule's kind.
        rule: RuleKind,
        /// The rule's note.
        note: Option<Note>,
        /// The command that regenerates the file, for a rule that names one; a server before
        /// 0.1.11 names none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recipe: Option<Recipe>,
        /// Other members' live claims that edited the same file.
        touched_by: Vec<Toucher>,
    },
    /// The path needs a live claim first.
    NeedsClaim,
    /// Another member holds the path's area.
    HeldBy {
        /// The holder.
        holder: Option<Handle>,
        /// The holder's item.
        item: ItemId,
        /// The holder's item's reference, when it has one.
        #[serde(default)]
        item_ref: Option<ExternalRef>,
        /// The area.
        area: QualifiedArea,
        /// The way on.
        reason: HeldReason,
        /// For a holder in review, the pull requests their claim waits for.
        #[serde(default)]
        prs: Vec<PrRef>,
        /// For a debt holder, the item of the caller's feature claim to declare the area on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        claim: Option<ItemId>,
        /// Another member's claim that already waits for the holder to hand the area over.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        waiting: Option<Toucher>,
        /// When the caller's request goes to the arbiters if the area is not handed over by then.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "time::serde::rfc3339::option"
        )]
        escalates_at: Option<OffsetDateTime>,
    },
    /// The holder granted the member edits in the area.
    Granted {
        /// The holder who granted.
        by: Option<Handle>,
        /// The area.
        area: QualifiedArea,
    },
}

impl Verdict {
    /// Whether the member may go ahead with the edit.
    pub fn permits(&self) -> bool {
        matches!(
            self,
            Self::Allowed | Self::AllowedWithNote { .. } | Self::Granted { .. }
        )
    }
}

/// `POST /v1/grants`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GrantRequest {
    /// The grantee's work item.
    pub item: ItemId,
    /// The area, as a person names it.
    pub area: String,
    /// The grantee.
    pub to: Handle,
}

/// A grant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    /// Its id.
    pub id: GrantId,
    /// The grantee's work item.
    pub item: ItemId,
    /// The area.
    pub area: QualifiedArea,
    /// The holder who granted.
    pub from: Handle,
    /// The member who may edit.
    pub to: Handle,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Who decided it, by its code: `holder`, or why yw gave it on the holder's behalf. Kept as
    /// the server sends it, so that a reason this client does not know yet still reads; `None`
    /// from a server that does not say.
    #[serde(default)]
    pub decided: Option<String>,
}

impl Grant {
    /// Who decided the grant, when this client knows the code (see [`decided_by`]).
    pub fn decision(&self) -> Option<GrantDecision> {
        decided_by(self.decided.as_deref())
    }
}

/// The decision a grant's `decided` code names, when this client knows it; `None` for no code or
/// one added after this client.
pub fn decided_by(code: Option<&str>) -> Option<GrantDecision> {
    code.and_then(|code| GrantDecision::parse(code).ok())
}

/// `POST /v1/grants`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Granted {
    /// The grant.
    pub grant: Grant,
    /// `false` when the same grant existed.
    pub created: bool,
    /// The grantee's item.
    #[serde(default)]
    pub item: Option<ItemName>,
}

/// `POST /v1/grant-requests`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GrantAskRequest {
    /// The caller's work item, the work that needs the edit.
    pub item: ItemId,
    /// The area, as a person names it.
    pub area: String,
}

/// What asking for a grant came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskOutcome {
    /// The holder was asked, in a conversation about the item of their claim.
    Asked,
    /// No live claim holds the area; the caller can claim it.
    Free,
    /// A live claim of the caller's own holds the area.
    Own,
    /// The holder's grant to the caller is already in force.
    Granted,
}

/// `POST /v1/grant-requests`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantAsked {
    /// What asking came to.
    pub outcome: AskOutcome,
    /// The holder asked, or who granted; `None` for an area that is free or the caller's own.
    pub holder: Option<Handle>,
    /// The item of the holder's claim that holds the area.
    pub holder_item: Option<ItemName>,
    /// The conversation that asks the holder, also when yw granted the request on the holder's
    /// behalf.
    pub thread_id: Option<ThreadId>,
    /// The caller's item.
    pub item: ItemName,
    /// The area.
    pub area: QualifiedArea,
    /// The grant yw gave on the holder's behalf as it was asked; `None` otherwise.
    #[serde(default)]
    pub grant_id: Option<GrantId>,
    /// Why yw gave that grant, by its code, kept as the server sends it so that a reason this
    /// client does not know yet still reads; `None` as `grant_id` is.
    #[serde(default)]
    pub decided: Option<String>,
}

impl GrantAsked {
    /// Why yw gave the grant on the holder's behalf, when it gave one and this client knows the
    /// code (see [`decided_by`]).
    pub fn decision(&self) -> Option<GrantDecision> {
        decided_by(self.decided.as_deref())
    }
}

/// `DELETE /v1/grants/{id}`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revoked {
    /// The grant withdrawn, by its grantor or an admin.
    pub grant: Grant,
}

/// A conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    /// Its id.
    pub id: ThreadId,
    /// Its subject.
    pub subject: Subject,
    /// The work item it is about.
    pub item: Option<ItemId>,
    /// Who started it: a member's handle, or `dibs`.
    pub author: Handle,
    /// Whether yw started it, in the project's name.
    #[serde(default)]
    pub system: bool,
    /// Whether it is addressed to every person in the project.
    pub to_project: bool,
    /// The members it is addressed to.
    pub to: Vec<Handle>,
    /// When it started.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// A message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Its id.
    pub id: MessageId,
    /// Its thread.
    pub thread: ThreadId,
    /// Who wrote it: a member's handle, or `dibs`.
    pub author: Handle,
    /// Whether yw wrote it, in the project's name.
    #[serde(default)]
    pub system: bool,
    /// The label of the session it was written from.
    pub label: SessionLabel,
    /// Its text.
    pub body: Body,
    /// How much it asks for its recipients' attention.
    #[serde(default)]
    pub importance: Importance,
    /// Whether each recipient is asked to acknowledge it.
    #[serde(default)]
    pub ack_required: bool,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// In a thread read, for a message that asks to be acknowledged: each recipient and when they
    /// acknowledged it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acks: Option<Vec<RecipientAck>>,
}

/// One recipient of a message that asks to be acknowledged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipientAck {
    /// The recipient.
    pub member: Handle,
    /// When they acknowledged it; `None` while they have not.
    #[serde(with = "time::serde::rfc3339::option")]
    pub acked_at: Option<OffsetDateTime>,
}

/// Whom a new thread goes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recipients {
    /// These members.
    Members(Vec<Handle>),
    /// Every person in the project.
    Project,
}

/// `POST /v1/threads`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartThread {
    /// The subject.
    pub subject: Subject,
    /// The recipients.
    pub to: Recipients,
    /// The work item it is about.
    pub item: Option<ItemId>,
    /// The label of the session it is written from.
    pub label: SessionLabel,
    /// The first message.
    pub body: Body,
    /// How much the first message asks for its recipients' attention.
    pub importance: Importance,
    /// Whether each recipient is asked to acknowledge the first message.
    pub ack_required: bool,
}

/// The JSON body of [`StartThread`].
#[derive(Serialize)]
pub(crate) struct StartThreadBody<'a> {
    subject: &'a Subject,
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<&'a [Handle]>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    to_project: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    item: Option<ItemId>,
    label: &'a SessionLabel,
    body: &'a Body,
    importance: Importance,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    ack_required: bool,
}

impl<'a> StartThreadBody<'a> {
    pub(crate) fn of(start: &'a StartThread) -> Self {
        let (to, to_project) = match &start.to {
            Recipients::Members(handles) => (Some(handles.as_slice()), false),
            Recipients::Project => (None, true),
        };
        Self {
            subject: &start.subject,
            to,
            to_project,
            item: start.item,
            label: &start.label,
            body: &start.body,
            importance: start.importance,
            ack_required: start.ack_required,
        }
    }
}

/// `POST /v1/threads`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    /// The thread.
    pub thread: Thread,
    /// Its first message.
    pub message: Message,
    /// The members it names none of whose sessions was seen within the last hour: it waits for
    /// their next session. Empty from a server that does not say.
    #[serde(default)]
    pub no_session_at_work: Vec<NoSessionAtWork>,
}

/// A recipient of what the caller sent none of whose sessions was seen within the last hour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoSessionAtWork {
    /// The recipient.
    pub member: Handle,
    /// Whether they hold a live claim, whose areas may be asked of them with a grant request.
    pub holds_live_claim: bool,
}

/// `POST /v1/threads/{id}/messages`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PostMessage {
    /// The label of the session it is written from.
    pub label: SessionLabel,
    /// The text.
    pub body: Body,
    /// How much it asks for its recipients' attention.
    pub importance: Importance,
    /// Whether each recipient is asked to acknowledge it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ack_required: bool,
}

/// `POST /v1/threads/{id}/messages`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Posted {
    /// The message.
    pub message: Message,
    /// The members it reaches none of whose sessions was seen within the last hour: it waits for
    /// their next session. Empty from a server that does not say.
    #[serde(default)]
    pub no_session_at_work: Vec<NoSessionAtWork>,
}

/// A conversation with its counts as the caller sees them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadSummary {
    /// The thread.
    pub thread: Thread,
    /// How many messages it has.
    pub messages: u64,
    /// How many the caller has not read and did not write.
    pub unread: u64,
    /// How many of the unread ones a member wrote; `None` from a server that does not split them.
    #[serde(default)]
    pub unread_from_people: Option<u64>,
    /// How many of the unread ones yw wrote; `None` from a server that does not split them.
    #[serde(default)]
    pub unread_from_dibs: Option<u64>,
    /// The member who wrote the newest unread message from people, when there is one and the
    /// server names them.
    #[serde(default)]
    pub last_unread_from: Option<Handle>,
    /// When its newest message was written.
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_message_at: Option<OffsetDateTime>,
    /// The highest importance among its messages.
    #[serde(default)]
    pub importance: Importance,
    /// How many of its messages ask the caller for an acknowledgement they have not given.
    #[serde(default)]
    pub awaiting_ack: u64,
}

/// `GET /v1/threads`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Threads {
    /// Newest activity first.
    pub threads: Vec<ThreadSummary>,
}

/// What `GET /v1/inbox` is asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct InboxRequest {
    /// Only the threads with unread messages.
    pub unread: bool,
    /// The messages awaiting the caller's acknowledgement too.
    pub unacked: bool,
    /// The messages still to be delivered to the caller's agent too.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub deliverable: bool,
}

/// A message still to be delivered to the caller's agent, with its thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deliverable {
    /// The thread.
    pub thread: Thread,
    /// The message.
    pub message: Message,
    /// Whether it awaits the caller's acknowledgement.
    #[serde(default)]
    pub awaiting_ack: bool,
    /// Whether acknowledging it grants something, as a wide claim's announcement grants edits.
    #[serde(default)]
    pub ack_grants: bool,
}

/// A delivery claimed for one of the caller's sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryRecord {
    /// What: a message's id, or `offer:<slot>:<deadline>`.
    pub subject: String,
    /// The session that delivers it.
    pub session_id: SessionId,
    /// When it was claimed.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// The answer of `POST /v1/messages/{id}/deliver` and `POST /v1/slots/{name}/offer/deliver`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivered {
    /// The delivery.
    pub delivery: DeliveryRecord,
}

/// A message awaiting the caller's acknowledgement, with its thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unacked {
    /// The thread.
    pub thread: Thread,
    /// The message.
    pub message: Message,
}

/// `GET /v1/inbox`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inbox {
    /// Newest activity first.
    pub threads: Vec<ThreadSummary>,
    /// The messages awaiting the caller's acknowledgement, newest first; empty unless asked for.
    #[serde(default)]
    pub unacked: Vec<Unacked>,
    /// The slots on offer to the caller.
    #[serde(default)]
    pub offers: Vec<PendingOffer>,
    /// The messages still to be delivered to the caller's agent, newest first; empty unless asked
    /// for.
    #[serde(default)]
    pub deliverable: Vec<Deliverable>,
    /// The grants asked of the caller that wait for their decision, newest first; empty from a
    /// server that does not list them.
    #[serde(default)]
    pub grant_asks: Vec<GrantAsk>,
    /// How many conversations the caller may read have unread messages from people and from
    /// yw; `None` from a server that does not count them.
    #[serde(default)]
    pub unread_conversations: Option<UnreadConversations>,
}

/// How many conversations have messages the caller has not read, by who wrote them; a
/// conversation with unread messages of both is counted in both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadConversations {
    /// The conversations with unread messages a member wrote.
    pub from_people: u64,
    /// The conversations with unread messages yw wrote.
    pub from_dibs: u64,
}

impl ThreadSummary {
    /// How many of its unread messages a member wrote. A server that does not split them counts
    /// every unread message here, so that nothing unread is hidden.
    pub fn unread_people(&self) -> u64 {
        self.unread_from_people.unwrap_or(self.unread)
    }

    /// How many of its unread messages yw wrote; none from a server that does not split them.
    pub fn unread_dibs(&self) -> u64 {
        self.unread_from_dibs.unwrap_or(0)
    }
}

impl Inbox {
    /// How many conversations have unread messages from people and from yw: the server's
    /// counts, or, from a server that does not count them, the threads of the answer counted by
    /// [`ThreadSummary::unread_people`] and [`ThreadSummary::unread_dibs`].
    pub fn unread(&self) -> UnreadConversations {
        self.unread_conversations.unwrap_or_else(|| {
            let count = |of: fn(&ThreadSummary) -> u64| {
                let counted = self
                    .threads
                    .iter()
                    .filter(|summary| of(summary) > 0)
                    .count();
                u64::try_from(counted).unwrap_or(u64::MAX)
            };
            UnreadConversations {
                from_people: count(ThreadSummary::unread_people),
                from_dibs: count(ThreadSummary::unread_dibs),
            }
        })
    }
}

/// A grant asked of the caller that waits for their decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantAsk {
    /// The conversation that asks.
    pub thread_id: ThreadId,
    /// The message that asked.
    pub message_id: MessageId,
    /// Who asks, and would be the grantee.
    pub asker: Handle,
    /// The asker's item, the grant's item.
    pub item: ItemName,
    /// The area.
    pub area: QualifiedArea,
    /// The item of the caller's claim that holds the area.
    pub holder_item: ItemName,
    /// When it was asked.
    #[serde(with = "time::serde::rfc3339")]
    pub asked_at: OffsetDateTime,
    /// Whether yw leaves it to the caller and never grants it on their behalf, because a revoke
    /// of theirs stands against it; `false` from a server that does not say.
    #[serde(default)]
    pub left_to_holder: bool,
}

/// An acknowledgement recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AckRecord {
    /// The message.
    pub message: MessageId,
    /// Its thread.
    pub thread: ThreadId,
    /// The recipient who acknowledged it.
    pub member: Handle,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// `POST /v1/messages/{id}/ack`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acked {
    /// The acknowledgement that stands: the new one, or the caller's first.
    pub ack: AckRecord,
    /// `false` when the caller had acknowledged the message before.
    pub created: bool,
    /// The grants it made: for a wide claim's announcement, one per area it asked about that the
    /// caller still holds.
    #[serde(default)]
    pub granted: Vec<Grant>,
    /// Whether the message announced a wide claim that has ended, so the acknowledgement granted
    /// nothing.
    #[serde(default)]
    pub announcement_ended: bool,
}

/// One recipient of a message the caller sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipientStatus {
    /// The recipient.
    pub member: Handle,
    /// When they read it.
    #[serde(with = "time::serde::rfc3339::option")]
    pub read_at: Option<OffsetDateTime>,
    /// When they acknowledged it.
    #[serde(with = "time::serde::rfc3339::option")]
    pub acked_at: Option<OffsetDateTime>,
}

/// `GET /v1/messages/{id}/status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageStatus {
    /// The thread.
    pub thread: Thread,
    /// The message.
    pub message: Message,
    /// Its recipients, ordered by handle.
    pub recipients: Vec<RecipientStatus>,
}

/// `GET /v1/threads/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadDetail {
    /// The thread.
    pub thread: Thread,
    /// Its messages, oldest first.
    pub messages: Vec<Message>,
}

/// `POST /v1/threads/{id}/read`'s and `POST /v1/threads/read`'s answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkedRead {
    /// How many messages were unread before.
    pub newly_read: u64,
}

/// Which messages `POST /v1/threads/read` marks read together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadTogether {
    /// Every message yw wrote that the caller may read.
    FromDibs,
    /// Every message of every conversation filed under this work item that the caller may read.
    Item(ItemId),
}

/// The JSON body of [`ReadTogether`].
#[derive(Serialize)]
pub(crate) struct ReadTogetherBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    item: Option<ItemId>,
}

impl ReadTogetherBody {
    /// The body naming `which`.
    pub(crate) const fn of(which: ReadTogether) -> Self {
        match which {
            ReadTogether::FromDibs => Self {
                from: Some("dibs"),
                item: None,
            },
            ReadTogether::Item(item) => Self {
                from: None,
                item: Some(item),
            },
        }
    }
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

/// What following the log tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Followed {
    /// The stream was opened with no event to go on from: it tells what happens from here on, and
    /// nothing of what happened before.
    FromHere,
    /// The next event.
    Event(Box<Event>),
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
    fn an_announcement_reads_whether_yw_acknowledged_it_leniently() {
        let announcement = |acked: serde_json::Value| -> Announcement {
            let mut value = json!({
                "to": "alice", "areas": ["api:billing"], "message_id": 4, "thread_id": 3,
            });
            if !acked.is_null() {
                value["acked_by_dibs"] = acked;
            }
            serde_json::from_value(value).unwrap()
        };
        assert_eq!(
            announcement(json!("untouched")).yw_ack(),
            Some(GrantDecision::Untouched)
        );
        let waiting = announcement(serde_json::Value::Null);
        assert_eq!(waiting.acked_by_dibs, None, "an older server says nothing");
        assert_eq!(waiting.yw_ack(), None);
        assert_eq!(
            announcement(json!(null)).acked_by_dibs,
            None,
            "it waits for the holder"
        );
        let later = announcement(json!("a_reason_added_later"));
        assert_eq!(later.acked_by_dibs.as_deref(), Some("a_reason_added_later"));
        assert_eq!(later.yw_ack(), None, "an unknown reason still reads");
    }

    #[test]
    fn a_grant_reads_who_decided_it_leniently() {
        let grant = |decided: serde_json::Value| -> Grant {
            let mut value = json!({
                "id": 7, "item": 2, "area": "api:billing", "from": "alice", "to": "bob",
                "created_at": "2026-03-02T09:00:00Z",
            });
            if !decided.is_null() {
                value["decided"] = decided;
            }
            serde_json::from_value(value).unwrap()
        };
        assert_eq!(
            grant(json!("in_review")).decision(),
            Some(GrantDecision::InReview)
        );
        assert_eq!(
            grant(json!("holder")).decision(),
            Some(GrantDecision::Holder)
        );
        let later = grant(json!("a_reason_added_later"));
        assert_eq!(later.decided.as_deref(), Some("a_reason_added_later"));
        assert_eq!(later.decision(), None, "an unknown reason still reads");
        assert_eq!(grant(serde_json::Value::Null).decided, None);

        let asked: GrantAsked = serde_json::from_value(json!({
            "outcome": "asked", "holder": "alice", "holder_item": null, "thread_id": 31,
            "item": {"id": 2, "ref": null, "title": "Search"}, "area": "api:billing",
        }))
        .unwrap();
        assert_eq!((asked.grant_id, asked.decision()), (None, None));
    }

    #[test]
    fn a_send_answer_from_a_server_that_names_nobody_without_a_session_lists_nobody() {
        let message = json!({
            "id": 41, "thread": 31, "author": "alice", "label": "web", "body": "Hello",
            "created_at": "2026-03-02T09:00:00Z",
        });
        let posted: Posted = serde_json::from_value(json!({"message": message})).unwrap();
        assert!(posted.no_session_at_work.is_empty());
        let named: Posted = serde_json::from_value(json!({
            "message": message,
            "no_session_at_work": [{"member": "bob", "holds_live_claim": true}],
        }))
        .unwrap();
        assert_eq!(
            named.no_session_at_work,
            [NoSessionAtWork {
                member: "bob".parse().unwrap(),
                holds_live_claim: true,
            }]
        );
    }

    #[test]
    fn a_heartbeat_answer_that_leaves_out_the_refreshed_claims_names_none() {
        let answer: Heartbeat =
            serde_json::from_value(json!({"reports_accepted": ["2026-03-02"]})).unwrap();
        assert!(answer.refreshed.is_empty());
        assert_eq!(answer.reports_accepted.len(), 1);
    }

    #[test]
    fn a_verdict_reads_its_tag_and_flattened_fields() {
        let verdict: PathVerdict = serde_json::from_value(json!({
            "repo": "api", "path": "src/billing/a.rs", "verdict": "held_by",
            "holder": "bob", "item": 3, "area": "api:billing", "reason": "ask_holder"
        }))
        .unwrap();
        assert_eq!(verdict.path.as_str(), "src/billing/a.rs");
        assert!(!verdict.verdict.permits());
        assert!(matches!(
            verdict.verdict,
            Verdict::HeldBy {
                item: ItemId(3),
                reason: HeldReason::AskHolder,
                ..
            }
        ));
        let unknown_reason: Verdict = serde_json::from_value(json!({
            "verdict": "held_by", "holder": null, "item": 3, "area": "api:billing",
            "reason": "wait_for_review"
        }))
        .unwrap();
        assert!(matches!(
            unknown_reason,
            Verdict::HeldBy {
                reason: HeldReason::Other,
                ..
            }
        ));
    }

    #[test]
    fn a_noted_verdict_reads_its_recipe_and_one_without_it() {
        let noted = |more: serde_json::Value| -> Verdict {
            let mut value = json!({
                "verdict": "allowed_with_note", "rule": "regenerate", "note": "never merge it",
                "touched_by": []
            });
            if let (Some(value), Some(more)) = (value.as_object_mut(), more.as_object()) {
                value.extend(more.clone());
            }
            serde_json::from_value(value).unwrap()
        };
        let Verdict::AllowedWithNote { recipe, .. } = noted(json!({"recipe": "make gen"})) else {
            panic!("not a noted verdict");
        };
        assert_eq!(recipe.as_ref().map(Recipe::as_str), Some("make gen"));
        let Verdict::AllowedWithNote { recipe, note, .. } = noted(json!({})) else {
            panic!("not a noted verdict");
        };
        assert_eq!(recipe, None, "a server before recipes names none");
        assert_eq!(note.as_ref().map(Note::as_str), Some("never merge it"));
    }

    #[test]
    fn a_verdict_with_a_field_this_client_does_not_know_still_reads() {
        let verdict: PathVerdict = serde_json::from_value(json!({
            "repo": "api", "path": "Cargo.lock", "verdict": "allowed_with_note",
            "rule": "regenerate", "note": null, "recipe": "make lock",
            "touched_by": [], "a_field_added_later": {"any": ["shape"]}
        }))
        .unwrap();
        assert!(verdict.verdict.permits());
        assert!(matches!(
            verdict.verdict,
            Verdict::AllowedWithNote {
                recipe: Some(_),
                ..
            }
        ));
        let plain: Verdict = serde_json::from_value(json!({
            "verdict": "allowed", "recipe": "make lock"
        }))
        .unwrap();
        assert_eq!(plain, Verdict::Allowed);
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

    fn claim_with(sources: Option<serde_json::Value>) -> Claim {
        let mut claim = json!({
            "item": 4, "holder": "bob", "session_id": 2, "host": "laptop", "areas": [],
            "claimed_at": "2026-01-02T03:04:05Z", "renewed_at": "2026-01-02T03:04:05Z",
            "last_seen": "2026-01-02T03:04:05Z", "branches": {"api": "bob/42-refunds"}
        });
        if let Some(sources) = sources {
            claim["branch_sources"] = sources;
        }
        serde_json::from_value(claim).unwrap()
    }

    #[test]
    fn a_claims_branch_sources_are_read_and_an_older_server_gives_none() {
        let api = RepoId::parse("api").unwrap();
        assert!(claim_with(None).branch_sources.is_empty());
        let named = claim_with(Some(json!({"api": "named"})));
        assert_eq!(named.branch_sources[&api], BranchSource::Named);
        let unknown = claim_with(Some(json!({"api": "forge_api"})));
        assert_eq!(unknown.branch_sources[&api], BranchSource::Other);
    }

    #[test]
    fn a_branch_source_is_told_in_words_and_an_unknown_one_in_none() {
        let words: Vec<Option<&str>> = [
            BranchSource::PullRequest,
            BranchSource::Worktree,
            BranchSource::Named,
            BranchSource::Checkout,
            BranchSource::Other,
        ]
        .into_iter()
        .map(BranchSource::words)
        .collect();
        assert_eq!(
            words,
            [
                Some("from its pull request"),
                Some("from its worktree"),
                Some("named"),
                Some("from the checkout"),
                None
            ]
        );
    }

    #[test]
    fn a_claim_and_a_review_send_their_branches_only_when_they_name_some() {
        let claim = ClaimRequest {
            session_id: SessionId(2),
            areas: Vec::new(),
            wide: None,
            kind: None,
            branches: BTreeMap::new(),
        };
        assert_eq!(
            serde_json::to_value(&claim).unwrap(),
            json!({"session_id": 2, "areas": []})
        );
        let named = ClaimRequest {
            branches: BTreeMap::from([(
                "acme/api".to_owned(),
                BranchName::parse("bob/42-refunds").unwrap(),
            )]),
            ..claim
        };
        assert_eq!(
            serde_json::to_value(&named).unwrap()["branches"],
            json!({"acme/api": "bob/42-refunds"})
        );
        let review = ReviewRequest {
            pr: PrRef::parse("acme/api#12").unwrap(),
            more: false,
            head: None,
        };
        assert_eq!(
            serde_json::to_value(&review).unwrap(),
            json!({"pr": "acme/api#12", "more": false})
        );
        let headed = ReviewRequest {
            head: Some(BranchName::parse("bob/42-refunds").unwrap()),
            ..review
        };
        assert_eq!(
            serde_json::to_value(&headed).unwrap()["head"],
            "bob/42-refunds"
        );
    }

    #[test]
    fn a_thread_goes_either_to_members_or_to_the_project() {
        let start = StartThread {
            subject: Subject::parse("hello").unwrap(),
            to: Recipients::Members(vec![Handle::parse("bob").unwrap()]),
            item: None,
            label: SessionLabel::parse("laptop/cli").unwrap(),
            body: Body::parse("hi").unwrap(),
            importance: Importance::Normal,
            ack_required: false,
        };
        assert_eq!(
            serde_json::to_value(StartThreadBody::of(&start)).unwrap(),
            json!({"subject": "hello", "to": ["bob"], "label": "laptop/cli", "body": "hi",
                   "importance": "normal"})
        );
        let project = StartThread {
            to: Recipients::Project,
            item: Some(ItemId(3)),
            importance: Importance::Urgent,
            ack_required: true,
            ..start
        };
        assert_eq!(
            serde_json::to_value(StartThreadBody::of(&project)).unwrap(),
            json!({"subject": "hello", "to_project": true, "item": 3, "label": "laptop/cli",
                   "body": "hi", "importance": "urgent", "ack_required": true})
        );
    }
}
