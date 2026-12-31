//! A store held in memory. One transaction runs at a time: `begin` waits for the previous one to end,
//! the transaction works on a copy, and only a commit puts the copy in place — unless a record of the
//! copy refers to one that does not exist, in which case the commit fails as a backend failure and
//! keeps nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use async_lock::{Mutex, MutexGuardArc};
use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::area::QualifiedArea;
use yw_domain::claim::{Claim, ClaimInstance};
use yw_domain::delivery::{Delivery, DeliverySubject};
use yw_domain::dependency::Dependency;
use yw_domain::escalation::settled_by;
use yw_domain::event::{Event, EventKind};
use yw_domain::grant::{AskedGrant, GrantAsk, GrantBlock, GrantDecision};
use yw_domain::handle::Handle;
use yw_domain::ids::{
    BatchId, EventId, GrantId, HoldId, ItemId, MemberId, MessageId, NoteId, NotificationId,
    ProjectId, SessionId, ThreadId,
};
use yw_domain::invitation::InvitationEnd;
use yw_domain::item::{
    EnvironmentName, EvidenceDigest, ExternalRef, FilePlace, Hold, HoldKind, ItemState, ItemStatus,
    Link, ModuleName, QaOutcome, Rank, Severity, Stage, Summary, WorkType,
};
use yw_domain::label::LabelName;
use yw_domain::member::{ExternalLogin, PersonRole};
use yw_domain::message::{Ack, Importance, Recipients, SessionLabel, speaks_for};
use yw_domain::notify::{ChannelAddress, ChannelKind, MailAddress, NotifySubject};
use yw_domain::paths::{RelPath, RepoPath};
use yw_domain::radar::{Footprint, FootprintDigest, FootprintEntry, Overlap, OverlapKey};
use yw_domain::repo::RepoId;
use yw_domain::report::{DayCounts, DayReport, HookReport, MachineId, ReportDay};
use yw_domain::reservation::SharedPath;
use yw_domain::review::PrRef;
use yw_domain::session::{CheckoutToken, HostName, SessionCheckout};
use yw_domain::settings::SettingsDocument;
use yw_domain::slot::SlotBoard;
use yw_domain::wide::WideAsk;
use yw_domain::worktree::{PoolKey, WorktreePool};

mod arrival;
mod files;
mod first_steps;
mod forge;
mod index;
mod ingest;
mod invitations;
mod labels;
mod news;
mod notes;
mod outbox;
mod run_orders;
mod run_pictures;
mod runs;
mod saved_texts;
mod subtasks;
mod tracker_tokens;
mod word_pictures;

use arrival::Arriving;
use files::StoredFile;
use first_steps::FirstStepState;
use forge::ForgeState;
use index::IndexState;
use ingest::IngestState;
use invitations::InvitationState;
use labels::LabelState;
use news::NewsState;
use outbox::OutboxState;
use run_orders::RunOrdersState;
use runs::RunsState;
use saved_texts::SavedTextState;
use tracker_tokens::TrackerTokenState;

use crate::item_facts::{ComputedLinks, PULL_REQUEST_EVENTS, ReportedPr, pull_requests};
use crate::ports::{
    AckRows, AskedGrantRows, ClaimRows, ClaimThreadRows, DeliveryRows, DependencyRows,
    EscalationRows, EventRows, EvidenceRows, GrantRows, HoldRows, ItemFacts, ItemKeyRows,
    ItemLinkRows, ItemRows, ItemStateRows, MemberRows, NotifyRows, ProjectRows, QueueRows,
    RadarRows, RaisedRows, ReportRows, SessionRows, SettingsRows, SlotRows, Store, StoreError,
    StoreResult, ThreadRows, TokenRows, Tx, UiSessionRows, WideAskRows, WorktreeRows,
};
use crate::records::{
    AskedGrantRecord, BotMessage, ChannelRecord, ChannelState, ClaimThread, CompletionRecord,
    DueSend, EscalationRecord, GivenEvidence, GivenReaction, GrantRecord, InProject, ItemFilter,
    ItemRecord, ItemTimes, KeptQa, MemberRecord, MessageRecord, Moved, NotificationRecord,
    NotificationState, ProjectRecord, PrunedEvents, QueueFilter, QueuePosition, QueuedItem,
    RaisedMessage, ReadMark, RunQuestionDelivery, SendGroup, SendRecord, SendState, SessionRecord,
    SourceKey, StoredNote, ThreadActivity, ThreadRecord, ThreadSummary, TokenRecord,
    UiSessionRecord, WideAskRecord, WrittenBy,
};
use crate::token::{TokenHash, TokenPrefix};
use yw_domain::project::{Ends, ProjectLook, ProjectSlug};

/// An announcement, with what yw did with it on its holder's behalf.
#[derive(Debug, Clone)]
struct StoredWideAsk {
    ask: WideAsk,
    /// When yw acknowledged it.
    dibs_acked_at: Option<OffsetDateTime>,
    /// When yw stopped judging it because it closed.
    settled_at: Option<OffsetDateTime>,
    /// Whether yw left it to its holder.
    left_to_holder: bool,
}

/// A request, with when it was settled and whether yw left it to its holder.
#[derive(Debug, Clone)]
struct StoredAskedGrant {
    asked: AskedGrant,
    settled_at: Option<OffsetDateTime>,
    left_to_holder: bool,
}

/// Every record of every project.
#[derive(Debug, Clone, Default)]
struct State {
    projects: BTreeMap<ProjectId, ProjectRecord>,
    members: BTreeMap<(ProjectId, MemberId), MemberRecord>,
    tokens: BTreeMap<TokenHash, InProject<TokenRecord>>,
    invitations: InvitationState,
    sessions: BTreeMap<(ProjectId, SessionId), SessionRecord>,
    session_checkouts: BTreeMap<(ProjectId, SessionId, CheckoutToken), SessionCheckout>,
    items: BTreeMap<(ProjectId, ItemId), ItemRecord>,
    item_parts: BTreeMap<(ProjectId, ItemId), ItemParts>,
    hold_keys: BTreeMap<(ProjectId, SourceKey), HoldId>,
    notes: Vec<(ProjectId, StoredNote)>,
    reactions: Vec<(ProjectId, GivenReaction)>,
    files: Vec<(ProjectId, StoredFile)>,
    news: NewsState,
    links: Vec<(ProjectId, Link)>,
    import_keys: BTreeMap<(ProjectId, SourceKey), ItemId>,
    evidence: Vec<(ProjectId, GivenEvidence)>,
    claims: BTreeMap<(ProjectId, ItemId), Claim>,
    dependencies: BTreeMap<(ProjectId, ItemId, ItemId), Dependency>,
    shared: BTreeSet<(ProjectId, SharedPath)>,
    footprints: BTreeMap<(ProjectId, ItemId, RepoId), (Footprint, BTreeSet<RelPath>)>,
    overlaps: BTreeMap<(ProjectId, OverlapKey), Overlap>,
    grants: BTreeMap<(ProjectId, GrantId), GrantRecord>,
    threads: BTreeMap<(ProjectId, ThreadId), ThreadRecord>,
    thread_keys: BTreeMap<(ProjectId, SourceKey), ThreadId>,
    messages: BTreeMap<(ProjectId, MessageId), MessageRecord>,
    message_keys: BTreeMap<(ProjectId, SourceKey), MessageId>,
    claim_threads: BTreeMap<(ProjectId, ThreadId), ClaimThread>,
    reads: BTreeMap<(ProjectId, MemberId, MessageId), OffsetDateTime>,
    acks: BTreeMap<(ProjectId, MessageId, MemberId), Ack>,
    wide_asks: BTreeMap<(ProjectId, MessageId), StoredWideAsk>,
    asked_grants: BTreeMap<(ProjectId, MessageId), StoredAskedGrant>,
    grant_blocks: BTreeMap<(ProjectId, BlockKey), GrantBlock>,
    escalations: BTreeMap<(ProjectId, MessageId), EscalationRecord>,
    slots: BTreeMap<ProjectId, SlotBoard>,
    worktrees: BTreeMap<(ProjectId, PoolKey), WorktreePool>,
    runs: RunsState,
    run_orders: RunOrdersState,
    deliveries: BTreeMap<(ProjectId, MemberId, DeliverySubject), Delivery>,
    raised: BTreeMap<(ProjectId, MessageId), (MemberId, OffsetDateTime)>,
    run_question_opt_ins: BTreeSet<(ProjectId, MemberId, ChannelKind)>,
    run_question_deliveries:
        BTreeMap<(ProjectId, MemberId, HoldId, ChannelKind), RunQuestionDelivery>,
    run_question_send_times: Vec<(ProjectId, MemberId, ChannelKind, OffsetDateTime)>,
    channels: BTreeMap<(ProjectId, MemberId, ChannelKind), ChannelRecord>,
    codes_drawn: BTreeMap<(ProjectId, MemberId, ChannelKind), OffsetDateTime>,
    notifications: BTreeMap<(ProjectId, NotificationId), NotificationRecord>,
    sends: BTreeMap<(ProjectId, NotificationId, ChannelKind), SendRecord>,
    calls: BTreeMap<(ProjectId, MemberId), OffsetDateTime>,
    events: Vec<Event>,
    last_event: u64,
    pruned_through: BTreeMap<ProjectId, EventId>,
    settings: BTreeMap<ProjectId, SettingsDocument>,
    saved_texts: SavedTextState,
    first_steps: FirstStepState,
    labels: LabelState,
    hook_reports: BTreeMap<(ProjectId, ReportDay, MemberId, MachineId), (HostName, DayCounts)>,
    pr_states: BTreeMap<(ProjectId, PrRef), (bool, OffsetDateTime)>,
    ui_sessions: BTreeMap<TokenHash, InProject<UiSessionRecord>>,
    index: IndexState,
    tracker_tokens: TrackerTokenState,
    outbox: OutboxState,
    ingest: IngestState,
    forge: ForgeState,
}

/// What an item holds beyond the facts of its record: the fields members set, its place in the
/// queue, its stage, its holds, the digests of the evidence given on it and what its last check came
/// to.
#[derive(Debug, Clone)]
struct ItemParts {
    severity: Option<Severity>,
    module: Option<ModuleName>,
    environment: Option<EnvironmentName>,
    work_type: Option<WorkType>,
    summary: Summary,
    parent: Option<ItemId>,
    labels: BTreeSet<LabelName>,
    rank: Rank,
    holds: Vec<Hold>,
    stage: Stage,
    evidence: BTreeSet<EvidenceDigest>,
    qa: Option<QaOutcome>,
}

impl ItemParts {
    /// The parts of a new item placed after `last`, at the stage its claim state goes with.
    fn new(status: ItemStatus, last: Option<&Rank>) -> StoreResult<Self> {
        let rank = Rank::between(last, None).map_err(|error| StoreError::Corrupt {
            what: format!("the queue: {error}"),
        })?;
        Ok(Self {
            severity: None,
            module: None,
            environment: None,
            work_type: None,
            summary: Summary::default(),
            parent: None,
            labels: BTreeSet::new(),
            rank,
            holds: Vec::new(),
            stage: first_stage(status),
            evidence: BTreeSet::new(),
            qa: None,
        })
    }

    /// The hold the last check left for a person, while it stands.
    fn qa_hold(&self) -> Option<&Hold> {
        let left = self.qa.as_ref()?.hold?;
        self.holds.iter().find(|hold| hold.id == left)
    }
}

/// The first stage, in the order work goes through them, an item in this claim state may be at.
fn first_stage(status: ItemStatus) -> Stage {
    Stage::ALL
        .into_iter()
        .find(|stage| stage.admits(status))
        .unwrap_or(Stage::Open)
}

/// What tells one revoke that sticks from another: the asker, their item and when they claimed it,
/// the holder, their item and when they claimed it, and the area as `repo:area`, in the order the
/// blocks are listed.
type BlockKey = (
    MemberId,
    ItemId,
    OffsetDateTime,
    MemberId,
    ItemId,
    OffsetDateTime,
    String,
);

fn block_key(block: &GrantBlock) -> BlockKey {
    (
        block.asker,
        block.asker_item,
        block.asker_claimed_at,
        block.holder,
        block.holder_item,
        block.holder_claimed_at,
        block.area.to_string(),
    )
}

/// The in-memory store.
#[derive(Debug, Default)]
pub struct MemoryStore {
    state: Arc<Mutex<State>>,
    /// Which commit from now on fails; 0 when none does.
    fail_commit_in: Arc<AtomicU32>,
    listings: Listings,
    footprint_reads: FootprintReads,
    footprint_listings: ProjectCounts,
    escalation_listings: ProjectCounts,
    escalation_writes: ProjectCounts,
}

/// How many times each thread's messages were listed, kept apart from the state so that a listing
/// counts whether its transaction commits or not.
type Listings = Arc<Mutex<BTreeMap<(ProjectId, ThreadId), u64>>>;

/// How many times the paths of each item's footprints were read, in any repository, kept apart
/// from the state so that a read counts whether its transaction commits or not.
type FootprintReads = Arc<Mutex<BTreeMap<(ProjectId, ItemId), u64>>>;

/// How many times something was done in each project — its footprints listed, its standing
/// escalations listed, an escalation written — kept apart from the state so that it counts whether
/// its transaction commits or not.
type ProjectCounts = Arc<Mutex<BTreeMap<ProjectId, u64>>>;

async fn count(counts: &ProjectCounts, project: ProjectId) {
    *counts.lock().await.entry(project).or_default() += 1;
}

async fn counted(counts: &ProjectCounts, project: ProjectId) -> u64 {
    counts.lock().await.get(&project).copied().unwrap_or(0)
}

impl MemoryStore {
    /// Makes the next commit fail as a store outage would, keeping nothing of that transaction.
    pub fn fail_next_commit(&self) {
        self.fail_commit_in(1);
    }

    /// Makes the `nth` commit from now on fail in that way, and those before it succeed.
    pub fn fail_commit_in(&self, nth: u32) {
        self.fail_commit_in.store(nth, Ordering::SeqCst);
    }

    /// Every event of every project, in log order.
    pub async fn all_events(&self) -> Vec<Event> {
        self.state.lock().await.events.clone()
    }

    /// How many times a transaction listed the messages of this thread, committed or not.
    pub async fn listings_of(&self, project: ProjectId, thread: ThreadId) -> u64 {
        self.listings
            .lock()
            .await
            .get(&(project, thread))
            .copied()
            .unwrap_or(0)
    }

    /// How many times a transaction read the paths of the footprints of the claim on this item, in
    /// any repository, committed or not.
    pub async fn footprint_reads_of(&self, project: ProjectId, item: ItemId) -> u64 {
        self.footprint_reads
            .lock()
            .await
            .get(&(project, item))
            .copied()
            .unwrap_or(0)
    }

    /// How many times a transaction listed the project's footprints, committed or not.
    pub async fn footprint_listings_of(&self, project: ProjectId) -> u64 {
        counted(&self.footprint_listings, project).await
    }

    /// How many times a transaction listed the project's standing escalations, committed or not.
    pub async fn escalation_listings_of(&self, project: ProjectId) -> u64 {
        counted(&self.escalation_listings, project).await
    }

    /// How many times a transaction stored an escalation or changed a stored one, committed or
    /// not.
    pub async fn escalation_writes_of(&self, project: ProjectId) -> u64 {
        counted(&self.escalation_writes, project).await
    }

    /// A transaction working on `work`: one that writes holds `guard`, and one that imports a
    /// project sees the store the project comes from.
    fn transaction(
        &self,
        guard: Option<MutexGuardArc<State>>,
        work: State,
        arriving: Option<Arriving>,
    ) -> MemoryTx {
        MemoryTx {
            guard,
            work,
            arriving,
            fail_commit_in: self.fail_commit_in.clone(),
            listings: self.listings.clone(),
            footprint_reads: self.footprint_reads.clone(),
            footprint_listings: self.footprint_listings.clone(),
            escalation_listings: self.escalation_listings.clone(),
            escalation_writes: self.escalation_writes.clone(),
        }
    }
}

#[async_trait]
impl Store for MemoryStore {
    async fn begin(&self) -> StoreResult<Box<dyn Tx>> {
        let guard = self.state.lock_arc().await;
        let work = guard.clone();
        Ok(Box::new(self.transaction(Some(guard), work, None)))
    }

    async fn read(&self) -> StoreResult<Box<dyn Tx>> {
        let work = self.state.lock().await.clone();
        Ok(Box::new(self.transaction(None, work, None)))
    }
}

/// A transaction of the in-memory store: one that writes holds the store's lock until it ends; one
/// that reads holds a copy of the state it started from and no lock.
struct MemoryTx {
    guard: Option<MutexGuardArc<State>>,
    work: State,
    arriving: Option<Arriving>,
    fail_commit_in: Arc<AtomicU32>,
    listings: Listings,
    footprint_reads: FootprintReads,
    footprint_listings: ProjectCounts,
    escalation_listings: ProjectCounts,
    escalation_writes: ProjectCounts,
}

fn outage() -> StoreError {
    StoreError::Backend(Box::new(std::io::Error::other("the store went away")))
}

fn dangling(what: &str) -> StoreError {
    StoreError::Backend(Box::new(std::io::Error::other(format!(
        "{what} refers to a record that does not exist"
    ))))
}

/// What makes a channel the link a member asked for: a change of any of it withdraws what they allowed
/// it to carry.
fn link_of(
    channel: &ChannelRecord,
) -> (
    &'static str,
    Option<&ChannelAddress>,
    Option<OffsetDateTime>,
    OffsetDateTime,
) {
    let (state, address, at) = match &channel.state {
        ChannelState::Pending { address, .. } => ("pending", address.as_ref(), None),
        ChannelState::Confirmed { address, at, .. } => ("confirmed", Some(address), Some(*at)),
        ChannelState::Broken { address, at, .. } => ("broken", Some(address), Some(*at)),
    };
    (state, address, at, channel.created_at)
}

impl State {
    /// Withdraws the member's wish to hear questions through the channel, and what was sent for it.
    fn remove_question_opt_in(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> bool {
        self.run_question_deliveries
            .retain(|(p, m, _, k), _| (*p, *m, *k) != (project, member, kind));
        self.run_question_opt_ins.remove(&(project, member, kind))
    }

    /// Whether the project takes no changes.
    fn is_closed(&self, project: ProjectId) -> bool {
        self.projects
            .get(&project)
            .is_some_and(|p| p.closed().is_some())
    }

    /// The first record that refers to a record of its project that does not exist, if any. Every
    /// reference is to a record of the same project; references are checked as a whole when a
    /// transaction commits, so a transaction may write its records in any order.
    fn dangling_reference(&self) -> Option<&'static str> {
        let project = |p: &ProjectId| self.projects.contains_key(p);
        let member = |p: ProjectId, m: MemberId| self.members.contains_key(&(p, m));
        let item = |p: ProjectId, i: ItemId| self.items.contains_key(&(p, i));
        let thread = |p: ProjectId, t: ThreadId| self.threads.contains_key(&(p, t));
        let checks: [(&'static str, bool); 57] = [
            ("a member", self.members.keys().all(|(p, _)| project(p))),
            (
                "a token",
                self.tokens
                    .values()
                    .all(|t| project(&t.project) && member(t.project, t.record.member)),
            ),
            (
                "an invitation",
                self.invitations.iter().all(|((p, _), (_, invitation))| {
                    let used_by = match invitation.end {
                        Some(InvitationEnd::Used { member, .. }) => Some(member),
                        Some(InvitationEnd::Withdrawn { .. }) | None => None,
                    };
                    let mut named = std::iter::once(invitation.by).chain(used_by);
                    project(p) && named.all(|m| member(*p, m))
                }),
            ),
            (
                "a session",
                self.sessions.iter().all(|((p, _), s)| member(*p, s.member)),
            ),
            (
                "a session's checkout",
                self.session_checkouts.iter().all(|((p, s, _), c)| {
                    member(*p, c.member) && self.sessions.contains_key(&(*p, *s))
                }),
            ),
            (
                "an item",
                self.items
                    .iter()
                    .all(|((p, _), i)| member(*p, i.created_by)),
            ),
            (
                "a claim",
                self.claims.iter().all(|((p, i), c)| {
                    item(*p, *i)
                        && member(*p, c.member)
                        && self.sessions.contains_key(&(*p, c.session))
                        && c.pending.values().all(|pending| item(*p, pending.from))
                }),
            ),
            (
                "a tracker token",
                self.tracker_tokens.members().all(|(p, m)| member(p, m)),
            ),
            (
                "a tracker action",
                self.outbox.action_references().all(|(p, i, m)| {
                    i.is_none_or(|i| item(p, i)) && m.is_none_or(|m| member(p, m))
                }),
            ),
            (
                "a token's allowance or write",
                self.outbox.token_members().all(|(p, m)| member(p, m)),
            ),
            (
                "a written board row",
                self.outbox.row_items().all(|(p, i)| item(p, i)),
            ),
            (
                "a merged pull request",
                self.ingest.pull_items().all(|(p, i)| item(p, i)),
            ),
            (
                "an item's index row",
                self.index.items().all(|(p, i)| item(p, i)),
            ),
            (
                "a dependency",
                self.dependencies
                    .keys()
                    .all(|(p, waiting, blocker)| item(*p, *waiting) && item(*p, *blocker)),
            ),
            (
                "a shared path",
                self.shared.iter().all(|(p, s)| item(*p, s.claim)),
            ),
            (
                "a footprint",
                self.footprints.keys().all(|(p, i, _)| item(*p, *i)),
            ),
            (
                "an overlap",
                self.overlaps
                    .iter()
                    .all(|((p, _), o)| o.items().iter().all(|i| item(*p, *i))),
            ),
            (
                "a grant",
                self.grants.iter().all(|((p, _), g)| {
                    item(*p, g.grant.item) && member(*p, g.grant.from) && member(*p, g.grant.to)
                }),
            ),
            (
                "a thread",
                self.threads.iter().all(|((p, _), t)| {
                    t.author.member().is_none_or(|m| member(*p, m))
                        && t.item.is_none_or(|i| item(*p, i))
                }),
            ),
            (
                "a thread's recipient",
                self.threads.iter().all(|((p, _), t)| match &t.recipients {
                    Recipients::Project => true,
                    Recipients::Members(members) => members.iter().all(|m| member(*p, *m)),
                }),
            ),
            (
                "a claim's conversation",
                self.claim_threads.iter().all(|((p, t), link)| {
                    thread(*p, *t) && item(*p, link.claim.item) && member(*p, link.claim.member)
                }),
            ),
            (
                "a message",
                self.messages.iter().all(|((p, _), m)| {
                    thread(*p, m.thread) && m.author.member().is_none_or(|a| member(*p, a))
                }),
            ),
            (
                "a read mark",
                self.reads.keys().all(|(p, m, message)| {
                    member(*p, *m) && self.messages.contains_key(&(*p, *message))
                }),
            ),
            (
                "an acknowledgement",
                self.acks.keys().all(|(p, message, m)| {
                    member(*p, *m) && self.messages.contains_key(&(*p, *message))
                }),
            ),
            (
                "a wide claim's announcement",
                self.wide_asks.iter().all(|((p, message), stored)| {
                    self.messages.contains_key(&(*p, *message))
                        && item(*p, stored.ask.item)
                        && member(*p, stored.ask.from)
                        && member(*p, stored.ask.to)
                }),
            ),
            (
                "a request for a grant",
                self.asked_grants.iter().all(|((p, message), stored)| {
                    self.messages.contains_key(&(*p, *message))
                        && item(*p, stored.asked.ask.item)
                        && member(*p, stored.asked.ask.asker)
                        && member(*p, stored.asked.holder)
                }),
            ),
            (
                "a revoke that sticks",
                self.grant_blocks.iter().all(|((p, _), block)| {
                    member(*p, block.asker)
                        && item(*p, block.asker_item)
                        && member(*p, block.holder)
                        && item(*p, block.holder_item)
                }),
            ),
            (
                "an escalation",
                self.escalations.iter().all(|((p, message), e)| {
                    self.messages.contains_key(&(*p, *message))
                        && thread(*p, e.thread)
                        && member(*p, e.by)
                        && e.arbiters.iter().all(|a| member(*p, *a))
                }),
            ),
            (
                "a slot hold, waiter or offer",
                self.slots.iter().all(|(p, board)| {
                    board.holds.iter().all(|h| {
                        member(*p, h.member)
                            && self.sessions.contains_key(&(*p, h.session))
                            && h.item.is_none_or(|i| item(*p, i))
                    }) && board.waiters.iter().all(|w| member(*p, w.member))
                        && board.offers.iter().all(|o| member(*p, o.member))
                }),
            ),
            (
                "a worktree hold",
                self.worktrees.iter().all(|((p, key), pool)| {
                    member(*p, key.member)
                        && pool.holds().iter().all(|h| {
                            self.sessions.contains_key(&(*p, h.holder.session()))
                                && h.item.id().is_none_or(|i| item(*p, i))
                        })
                }),
            ),
            ("a run", self.runs.members().all(|(p, m)| member(p, m))),
            ("a run's item", self.runs.items().all(|(p, i)| item(p, i))),
            (
                "the run of what was said to one, was changed by it or shows it",
                self.runs.with_more().all(|(p, run)| self.runs.has(p, run)),
            ),
            (
                "a listener's or an order's member",
                self.run_orders.members().all(|(p, m)| member(p, m)),
            ),
            (
                "an order's item",
                self.run_orders.items().all(|(p, i)| item(p, i)),
            ),
            (
                "an order's run",
                self.run_orders.runs().all(|(p, run)| self.runs.has(p, run)),
            ),
            (
                "a delivery",
                self.deliveries.iter().all(|((p, m, _), d)| {
                    member(*p, *m) && self.sessions.contains_key(&(*p, d.session))
                }),
            ),
            (
                "a counted message",
                self.raised.iter().all(|((p, message), (m, _))| {
                    member(*p, *m) && self.messages.contains_key(&(*p, *message))
                }),
            ),
            (
                "a recorded call",
                self.calls.keys().all(|(p, m)| member(*p, *m)),
            ),
            (
                "a channel",
                self.channels.keys().all(|(p, m, _)| member(*p, *m)),
            ),
            (
                "a code drawn",
                self.codes_drawn.keys().all(|(p, m, _)| member(*p, *m)),
            ),
            (
                "a notification",
                self.notifications
                    .iter()
                    .all(|((p, _), n)| member(*p, n.member) && thread(*p, n.thread)),
            ),
            (
                "a notification's send",
                self.sends
                    .keys()
                    .all(|(p, n, _)| self.notifications.contains_key(&(*p, *n))),
            ),
            ("an event", self.events.iter().all(|e| project(&e.project))),
            ("a settings document", self.settings.keys().all(project)),
            (
                "a hook report",
                self.hook_reports.keys().all(|(p, _, m, _)| member(*p, *m)),
            ),
            (
                "a pull request's state",
                self.pr_states.keys().all(|(p, _)| project(p)),
            ),
            (
                "a browser session",
                self.ui_sessions.values().all(|s| {
                    member(s.project, s.record.member)
                        && self
                            .tokens
                            .get(&s.record.token)
                            .is_some_and(|t| t.project == s.project)
                }),
            ),
            (
                "a note",
                self.notes
                    .iter()
                    .all(|(p, stored)| item(*p, stored.note.item) && member(*p, stored.note.by)),
            ),
            ("a follow or read news", self.news.holds(item, member)),
            (
                "a saved text",
                self.saved_texts.keys().all(|(p, by, _)| member(*p, *by)),
            ),
            (
                "a step to a first run",
                self.first_steps.iter().all(|(p, by, _)| member(*p, *by)),
            ),
            ("a label", self.labels.keys().all(|(p, _)| project(p))),
            (
                "a reaction",
                self.reactions.iter().all(|(p, given)| {
                    member(*p, given.by)
                        && self
                            .notes
                            .iter()
                            .any(|(of, stored)| of == p && stored.note.id == given.note)
                }),
            ),
            (
                "a file",
                self.files.iter().all(|(p, stored)| {
                    let file = &stored.file;
                    let on_note = |note: NoteId| {
                        let mut notes = self.notes.iter();
                        notes.any(|(of, stored)| of == p && stored.note.id == note)
                    };
                    let placed = match file.place {
                        FilePlace::Note(note) => on_note(note),
                        FilePlace::Item | FilePlace::Draft => true,
                    };
                    placed && item(*p, file.item) && member(*p, file.by)
                }),
            ),
            (
                "a link",
                self.links
                    .iter()
                    .all(|(p, l)| item(*p, l.from) && item(*p, l.to) && member(*p, l.by)),
            ),
            (
                "an item's parts",
                self.item_parts.iter().all(|((p, i), parts)| {
                    item(*p, *i)
                        && parts.parent.is_none_or(|parent| item(*p, parent))
                        && (parts.labels.iter())
                            .all(|label| self.labels.contains_key(&(*p, label.clone())))
                        && parts.holds.iter().all(|hold| member(*p, hold.set_by))
                        && parts.qa.iter().all(|outcome| member(*p, outcome.by))
                }),
            ),
        ];
        checks
            .into_iter()
            .find(|(_, holds)| !holds)
            .map(|(what, _)| what)
    }
}

#[async_trait]
impl Tx for MemoryTx {
    async fn commit(self: Box<Self>) -> StoreResult<()> {
        let this = *self;
        let Some(mut guard) = this.guard else {
            return Err(StoreError::Backend(Box::new(std::io::Error::other(
                "a transaction for reading commits nothing",
            ))));
        };
        let commits = &this.fail_commit_in;
        let nth = commits.try_update(Ordering::SeqCst, Ordering::SeqCst, |nth| nth.checked_sub(1));
        if nth == Ok(1) {
            return Err(outage());
        }
        if let Some(what) = this.work.dangling_reference() {
            return Err(dangling(what));
        }
        *guard = this.work;
        Ok(())
    }
}

#[async_trait]
impl ProjectRows for MemoryTx {
    async fn insert_project(&mut self, project: &ProjectRecord) -> StoreResult<()> {
        let taken = self.work.projects.contains_key(&project.id)
            || self.work.projects.values().any(|p| p.slug == project.slug);
        if taken {
            return Err(StoreError::Duplicate);
        }
        self.work.projects.insert(project.id, project.clone());
        Ok(())
    }

    async fn project(&mut self, id: ProjectId) -> StoreResult<Option<ProjectRecord>> {
        Ok(self.work.projects.get(&id).cloned())
    }

    async fn project_by_slug(&mut self, slug: &ProjectSlug) -> StoreResult<Option<ProjectRecord>> {
        Ok(self
            .work
            .projects
            .values()
            .find(|p| p.slug == *slug)
            .cloned())
    }

    async fn project_ids(&mut self) -> StoreResult<Vec<ProjectId>> {
        Ok(self.work.projects.values().map(|p| p.id).collect())
    }

    async fn live_project_ids(&mut self) -> StoreResult<Vec<ProjectId>> {
        Ok(self
            .work
            .projects
            .values()
            .filter(|p| p.closed().is_none())
            .map(|p| p.id)
            .collect())
    }

    async fn set_project_moved(
        &mut self,
        project: ProjectId,
        moved: Option<&Moved>,
    ) -> StoreResult<()> {
        if let Some(record) = self.work.projects.get_mut(&project) {
            record.moved = moved.cloned();
        }
        Ok(())
    }

    async fn set_project_look(
        &mut self,
        project: ProjectId,
        look: &ProjectLook,
    ) -> StoreResult<()> {
        if let Some(record) = self.work.projects.get_mut(&project) {
            record.look = look.clone();
        }
        Ok(())
    }

    async fn set_project_ends(
        &mut self,
        project: ProjectId,
        ends: Option<&Ends>,
    ) -> StoreResult<()> {
        if let Some(record) = self.work.projects.get_mut(&project) {
            record.ends = ends.copied();
        }
        Ok(())
    }

    async fn ended_project_ids(&mut self, now: OffsetDateTime) -> StoreResult<Vec<ProjectId>> {
        let projects = self.work.projects.values();
        let mut over: Vec<(OffsetDateTime, ProjectId)> = projects
            .filter_map(|p| {
                p.ends
                    .filter(|ends| ends.is_over(now))
                    .map(|e| (e.at, p.id))
            })
            .collect();
        over.sort_unstable();
        Ok(over.into_iter().map(|(_, id)| id).collect())
    }
}

#[async_trait]
impl MemberRows for MemoryTx {
    async fn insert_member(
        &mut self,
        project: ProjectId,
        member: &MemberRecord,
    ) -> StoreResult<()> {
        let taken = self.work.members.contains_key(&(project, member.id))
            || self
                .work
                .members
                .iter()
                .any(|((p, _), m)| *p == project && m.handle == member.handle);
        if taken {
            return Err(StoreError::Duplicate);
        }
        self.work
            .members
            .insert((project, member.id), member.clone());
        Ok(())
    }

    async fn member(
        &mut self,
        project: ProjectId,
        id: MemberId,
    ) -> StoreResult<Option<MemberRecord>> {
        Ok(self.work.members.get(&(project, id)).cloned())
    }

    async fn member_by_handle(
        &mut self,
        project: ProjectId,
        handle: &Handle,
    ) -> StoreResult<Option<MemberRecord>> {
        Ok(self
            .work
            .members
            .iter()
            .find(|((p, _), m)| *p == project && m.handle == *handle)
            .map(|(_, m)| m.clone()))
    }

    async fn members(&mut self, project: ProjectId) -> StoreResult<Vec<MemberRecord>> {
        let mut members: Vec<MemberRecord> = self
            .work
            .members
            .iter()
            .filter(|((p, _), _)| *p == project)
            .map(|(_, m)| m.clone())
            .collect();
        members.sort_by(|a, b| a.handle.cmp(&b.handle));
        Ok(members)
    }

    async fn set_external_login(
        &mut self,
        project: ProjectId,
        member: MemberId,
        login: &ExternalLogin,
    ) -> StoreResult<()> {
        if let Some(record) = self.work.members.get_mut(&(project, member)) {
            record.external_login = Some(login.clone());
        }
        Ok(())
    }

    async fn set_member_role(
        &mut self,
        project: ProjectId,
        member: MemberId,
        role: PersonRole,
    ) -> StoreResult<()> {
        if let Some(record) = self.work.members.get_mut(&(project, member)) {
            record.role = role.into();
        }
        Ok(())
    }

    async fn remove_member(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        self.work
            .remove_question_opt_in(project, member, ChannelKind::Email);
        self.work
            .remove_question_opt_in(project, member, ChannelKind::Telegram);
        self.work
            .run_question_send_times
            .retain(|(p, m, _, _)| (*p, *m) != (project, member));

        if let Some(record) = self.work.members.get_mut(&(project, member))
            && record.removed_at.is_none()
        {
            record.removed_at = Some(at);
        }
        Ok(())
    }

    async fn last_call(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Option<OffsetDateTime>> {
        Ok(self.work.calls.get(&(project, member)).copied())
    }

    async fn record_call(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        self.work.calls.insert((project, member), at);
        Ok(())
    }

    async fn last_calls(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(MemberId, OffsetDateTime)>> {
        Ok(self
            .work
            .calls
            .iter()
            .filter(|((p, _), _)| *p == project)
            .map(|((_, member), at)| (*member, *at))
            .collect())
    }
}

#[async_trait]
impl TokenRows for MemoryTx {
    async fn insert_token(&mut self, project: ProjectId, token: &TokenRecord) -> StoreResult<()> {
        let taken = self.work.tokens.contains_key(&token.hash)
            || self
                .work
                .tokens
                .values()
                .any(|t| t.project == project && t.record.prefix == token.prefix);
        if taken {
            return Err(StoreError::Duplicate);
        }
        self.work.tokens.insert(
            token.hash.clone(),
            InProject {
                project,
                record: token.clone(),
            },
        );
        Ok(())
    }

    async fn token_by_hash(
        &mut self,
        hash: &TokenHash,
    ) -> StoreResult<Option<InProject<TokenRecord>>> {
        Ok(self.work.tokens.get(hash).cloned())
    }

    async fn token_by_prefix(
        &mut self,
        project: ProjectId,
        prefix: &TokenPrefix,
    ) -> StoreResult<Option<TokenRecord>> {
        Ok(self
            .work
            .tokens
            .values()
            .find(|t| t.project == project && t.record.prefix == *prefix)
            .map(|t| t.record.clone()))
    }

    async fn tokens_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<TokenRecord>> {
        let mut tokens: Vec<TokenRecord> = self
            .work
            .tokens
            .values()
            .filter(|t| t.project == project && t.record.member == member)
            .map(|t| t.record.clone())
            .collect();
        tokens.sort_by(|a, b| (a.created_at, &a.hash).cmp(&(b.created_at, &b.hash)));
        Ok(tokens)
    }

    async fn revoke_token(
        &mut self,
        project: ProjectId,
        hash: &TokenHash,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        if let Some(token) = self.work.tokens.get_mut(hash)
            && token.project == project
            && token.record.revoked_at.is_none()
        {
            token.record.revoked_at = Some(at);
        }
        Ok(())
    }
}

#[async_trait]
impl SessionRows for MemoryTx {
    async fn session(
        &mut self,
        project: ProjectId,
        id: SessionId,
    ) -> StoreResult<Option<SessionRecord>> {
        Ok(self.work.sessions.get(&(project, id)).cloned())
    }

    async fn session_by_label(
        &mut self,
        project: ProjectId,
        member: MemberId,
        label: &SessionLabel,
    ) -> StoreResult<Option<SessionRecord>> {
        Ok(self
            .work
            .sessions
            .iter()
            .find(|((p, _), s)| *p == project && s.member == member && s.label == *label)
            .map(|(_, s)| s.clone()))
    }

    async fn save_session(
        &mut self,
        project: ProjectId,
        session: &SessionRecord,
    ) -> StoreResult<()> {
        let label_taken = self.work.sessions.iter().any(|((p, id), s)| {
            *p == project
                && *id != session.id
                && s.member == session.member
                && s.label == session.label
        });
        if label_taken {
            return Err(StoreError::Duplicate);
        }
        self.work
            .sessions
            .insert((project, session.id), session.clone());
        Ok(())
    }

    async fn save_session_checkout(
        &mut self,
        project: ProjectId,
        checkout: &SessionCheckout,
    ) -> StoreResult<()> {
        self.work.session_checkouts.insert(
            (project, checkout.session, checkout.checkout.clone()),
            checkout.clone(),
        );
        Ok(())
    }

    async fn session_checkouts(
        &mut self,
        project: ProjectId,
        member: MemberId,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<SessionCheckout>> {
        let mut found: Vec<SessionCheckout> = self
            .work
            .session_checkouts
            .iter()
            .filter(|((p, _, _), c)| *p == project && c.member == member && c.reported_at >= since)
            .map(|(_, c)| c.clone())
            .collect();
        found.sort_by(|a, b| (&a.checkout, a.session).cmp(&(&b.checkout, b.session)));
        Ok(found)
    }

    async fn members_seen_since(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
    ) -> StoreResult<BTreeSet<MemberId>> {
        Ok(self
            .work
            .sessions
            .iter()
            .filter(|((p, _), s)| *p == project && s.is_open() && s.last_seen >= since)
            .map(|(_, s)| s.member)
            .collect())
    }

    async fn forget_session_checkouts(
        &mut self,
        project: ProjectId,
        session: SessionId,
    ) -> StoreResult<()> {
        self.work
            .session_checkouts
            .retain(|(p, s, _), _| !(*p == project && *s == session));
        Ok(())
    }

    async fn delete_session_checkouts_before(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<u64> {
        let count = self.work.session_checkouts.len();
        self.work
            .session_checkouts
            .retain(|(p, _, _), c| !(*p == project && c.reported_at < before));
        Ok(u64::try_from(count - self.work.session_checkouts.len()).unwrap_or(u64::MAX))
    }
}

#[async_trait]
impl ItemRows for MemoryTx {
    async fn insert_item(&mut self, project: ProjectId, item: &ItemRecord) -> StoreResult<()> {
        let taken = self.work.items.contains_key(&(project, item.id))
            || item.external_ref.as_ref().is_some_and(|reference| {
                self.work
                    .items
                    .iter()
                    .any(|((p, _), i)| *p == project && i.external_ref.as_ref() == Some(reference))
            });
        if taken {
            return Err(StoreError::Duplicate);
        }
        let last = self
            .work
            .item_parts
            .iter()
            .filter(|((p, _), _)| *p == project)
            .map(|(_, parts)| &parts.rank)
            .max();
        let parts = ItemParts::new(item.status, last)?;
        self.work.item_parts.insert((project, item.id), parts);
        self.work.items.insert((project, item.id), item.clone());
        Ok(())
    }

    async fn item(&mut self, project: ProjectId, id: ItemId) -> StoreResult<Option<ItemRecord>> {
        Ok(self.work.items.get(&(project, id)).cloned())
    }

    async fn item_by_ref(
        &mut self,
        project: ProjectId,
        reference: &ExternalRef,
    ) -> StoreResult<Option<ItemRecord>> {
        Ok(self
            .work
            .items
            .iter()
            .find(|((p, _), i)| *p == project && i.external_ref.as_ref() == Some(reference))
            .map(|(_, i)| i.clone()))
    }

    async fn items_of(
        &mut self,
        project: ProjectId,
        ids: &BTreeSet<ItemId>,
    ) -> StoreResult<Vec<ItemRecord>> {
        Ok(ids
            .iter()
            .filter_map(|id| self.work.items.get(&(project, *id)).cloned())
            .collect())
    }

    async fn items(
        &mut self,
        project: ProjectId,
        filter: &ItemFilter,
    ) -> StoreResult<Vec<ItemRecord>> {
        let held_by = |item: ItemId, member: MemberId| {
            self.work
                .claims
                .get(&(project, item))
                .is_some_and(|claim| claim.member == member)
        };
        Ok(self
            .work
            .items
            .iter()
            .filter(|((p, _), _)| *p == project)
            .map(|(_, item)| item)
            .filter(|item| filter.status.is_none_or(|status| item.status == status))
            .filter(|item| filter.holder.is_none_or(|member| held_by(item.id, member)))
            .filter(|item| {
                filter
                    .external_ref
                    .as_ref()
                    .is_none_or(|reference| item.external_ref.as_ref() == Some(reference))
            })
            .cloned()
            .collect())
    }

    async fn item_ids_after(
        &mut self,
        project: ProjectId,
        after: Option<ItemId>,
        limit: usize,
    ) -> StoreResult<Vec<ItemId>> {
        let theirs = self.work.items.keys().filter(|(of, _)| *of == project);
        let ids = theirs.map(|(_, id)| *id);
        let next = ids.filter(|id| after.is_none_or(|after| *id > after));
        Ok(next.take(limit).collect())
    }

    async fn count_items(&mut self, project: ProjectId) -> StoreResult<u64> {
        let theirs = self.work.items.keys().filter(|(of, _)| *of == project);
        Ok(theirs.count() as u64)
    }

    async fn set_item_status(
        &mut self,
        project: ProjectId,
        id: ItemId,
        status: ItemStatus,
    ) -> StoreResult<()> {
        if let Some(item) = self.work.items.get_mut(&(project, id)) {
            item.status = status;
        }
        Ok(())
    }

    async fn update_item(&mut self, project: ProjectId, item: &ItemRecord) -> StoreResult<()> {
        if let Some(stored) = self.work.items.get_mut(&(project, item.id)) {
            stored.set_meta(item.meta());
            stored.source = item.source.clone();
        }
        Ok(())
    }
}

impl MemoryTx {
    /// The parts of a stored item.
    fn parts(&self, project: ProjectId, id: ItemId) -> StoreResult<&ItemParts> {
        self.work
            .item_parts
            .get(&(project, id))
            .ok_or_else(|| StoreError::Corrupt {
                what: format!("item {id} has no rank or stage"),
            })
    }
}

#[async_trait]
impl ItemStateRows for MemoryTx {
    async fn item_state(
        &mut self,
        project: ProjectId,
        id: ItemId,
    ) -> StoreResult<Option<ItemState>> {
        let Some(item) = self.work.items.get(&(project, id)).cloned() else {
            return Ok(None);
        };
        let parts = self.parts(project, id)?.clone();
        Ok(Some(ItemState {
            id: item.id,
            external_ref: item.external_ref,
            title: item.title,
            status: item.status,
            repository: item.repository,
            areas_hint: item.areas_hint,
            priority: item.priority,
            source_status: item.source_status,
            closed: item.closed,
            source: item.source,
            created_by: item.created_by,
            tracker_author: item.tracker_author,
            created_at: item.created_at,
            severity: parts.severity,
            module: parts.module,
            environment: parts.environment,
            work_type: parts.work_type,
            summary: parts.summary,
            parent: parts.parent,
            labels: parts.labels,
            rank: parts.rank,
            holds: parts.holds,
            stage: parts.stage,
            evidence: parts.evidence,
            qa: parts.qa,
        }))
    }

    async fn save_item_state(&mut self, project: ProjectId, state: &ItemState) -> StoreResult<()> {
        let Some(item) = self.work.items.get_mut(&(project, state.id)) else {
            return Ok(());
        };
        item.title = state.title.clone();
        item.status = state.status;
        item.areas_hint = state.areas_hint.clone();
        item.priority = state.priority;
        if let Some(parts) = self.work.item_parts.get_mut(&(project, state.id)) {
            parts.severity = state.severity;
            parts.module = state.module.clone();
            parts.environment = state.environment.clone();
            parts.work_type = state.work_type.clone();
            parts.summary = state.summary.clone();
            parts.parent = state.parent;
            parts.labels = state.labels.clone();
            parts.rank = state.rank.clone();
            parts.holds = state.holds.clone();
            parts.stage = state.stage;
            if state.qa.is_some() {
                parts.qa = state.qa.clone();
            }
        }
        let kept: BTreeSet<HoldId> = self
            .work
            .item_parts
            .iter()
            .filter(|((p, _), _)| *p == project)
            .flat_map(|(_, parts)| parts.holds.iter().map(|hold| hold.id))
            .collect();
        self.work
            .run_question_deliveries
            .retain(|(p, _, hold, _), _| *p != project || kept.contains(hold));
        self.work
            .hold_keys
            .retain(|(p, _), hold| *p != project || kept.contains(hold));
        Ok(())
    }

    async fn item_stage(&mut self, project: ProjectId, id: ItemId) -> StoreResult<Option<Stage>> {
        Ok(self
            .work
            .item_parts
            .get(&(project, id))
            .map(|parts| parts.stage))
    }

    async fn set_item_stage(
        &mut self,
        project: ProjectId,
        id: ItemId,
        stage: Stage,
    ) -> StoreResult<()> {
        if let Some(parts) = self.work.item_parts.get_mut(&(project, id)) {
            parts.stage = stage;
        }
        Ok(())
    }

    async fn mark_qa_went_back(&mut self, project: ProjectId, id: ItemId) -> StoreResult<()> {
        let parts = self.work.item_parts.get_mut(&(project, id));
        if let Some(outcome) = parts.and_then(|parts| parts.qa.as_mut()) {
            outcome.went_back = true;
        }
        Ok(())
    }

    async fn qa_outcomes_of(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, KeptQa>> {
        let kept = |id: &ItemId| {
            let parts = self.work.item_parts.get(&(project, *id))?;
            let outcome = parts.qa.clone()?;
            Some(KeptQa {
                waits: parts.qa_hold().cloned(),
                outcome,
            })
        };
        Ok(items
            .iter()
            .filter_map(|id| kept(id).map(|kept| (*id, kept)))
            .collect())
    }
}

#[async_trait]
impl QueueRows for MemoryTx {
    async fn queue(&mut self, project: ProjectId) -> StoreResult<Vec<QueuedItem>> {
        let mut queue = Vec::new();
        for ((p, id), item) in &self.work.items {
            if *p != project {
                continue;
            }
            queue.push(QueuedItem {
                id: *id,
                rank: self.parts(project, *id)?.rank.clone(),
                priority: item.priority,
                status: item.status,
            });
        }
        queue.sort_by(|a, b| (&a.rank, a.id).cmp(&(&b.rank, b.id)));
        Ok(queue)
    }

    async fn items_in_queue(
        &mut self,
        project: ProjectId,
        filter: &QueueFilter,
        after: Option<&QueuePosition>,
        limit: usize,
    ) -> StoreResult<Vec<ItemState>> {
        let mut states = Vec::new();
        let ids: Vec<ItemId> = self
            .work
            .items
            .keys()
            .filter(|(p, _)| *p == project)
            .map(|(_, id)| *id)
            .collect();
        for id in ids {
            let Some(state) = self.item_state(project, id).await? else {
                continue;
            };
            let place = QueuePosition {
                rank: state.rank.clone(),
                id,
            };
            let holder = self
                .work
                .claims
                .get(&(project, id))
                .map(|claim| claim.member);
            let matches = after.is_none_or(|after| place > *after)
                && (filter.stages.is_empty() || filter.stages.contains(&state.stage))
                && filter
                    .module
                    .as_ref()
                    .is_none_or(|module| state.module.as_ref() == Some(module))
                && filter
                    .severity
                    .is_none_or(|severity| state.severity == Some(severity))
                && filter.holder.is_none_or(|member| holder == Some(member))
                && filter
                    .parent
                    .is_none_or(|parent| state.parent == Some(parent))
                && filter
                    .held
                    .is_none_or(|held| held != state.holds.is_empty())
                && (filter.labels.as_ref()).is_none_or(|wanted| wanted.matches(&state.labels))
                && filter.published.as_ref().is_none_or(|wanted| {
                    let published = state.external_ref.as_ref().is_some_and(|reference| {
                        let text = reference.to_string();
                        wanted
                            .prefixes
                            .iter()
                            .any(|prefix| text.starts_with(prefix.as_str()))
                    });
                    published == wanted.published
                });
            if matches {
                states.push(state);
            }
        }
        states.sort_by(|a, b| (&a.rank, a.id).cmp(&(&b.rank, b.id)));
        states.truncate(limit);
        Ok(states)
    }
}

#[async_trait]
impl HoldRows for MemoryTx {
    async fn items_waiting_for(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<ItemId>> {
        Ok(self
            .work
            .item_parts
            .iter()
            .filter(|((p, _), parts)| {
                *p == project
                    && parts.holds.iter().any(|hold| {
                        matches!(&hold.kind, HoldKind::UntilItem(until) if until.item == item)
                    })
            })
            .map(|((_, id), _)| *id)
            .collect())
    }

    async fn held_items(&mut self, project: ProjectId) -> StoreResult<Vec<ItemId>> {
        Ok(self
            .work
            .item_parts
            .iter()
            .filter(|((p, _), parts)| *p == project && !parts.holds.is_empty())
            .map(|((_, id), _)| *id)
            .collect())
    }

    async fn all_holds(&mut self, project: ProjectId) -> StoreResult<Vec<(ItemId, Hold)>> {
        Ok(self
            .work
            .item_parts
            .iter()
            .filter(|((p, _), _)| *p == project)
            .flat_map(|((_, id), parts)| parts.holds.iter().map(|hold| (*id, hold.clone())))
            .collect())
    }

    async fn hold_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<(ItemId, Hold)>> {
        let Some(id) = self.work.hold_keys.get(&(project, key.clone())).copied() else {
            return Ok(None);
        };
        Ok(self
            .work
            .item_parts
            .iter()
            .filter(|((p, _), _)| *p == project)
            .find_map(|((_, item), parts)| {
                parts
                    .holds
                    .iter()
                    .find(|hold| hold.id == id)
                    .map(|hold| (*item, hold.clone()))
            }))
    }

    async fn set_hold_source_key(
        &mut self,
        project: ProjectId,
        hold: HoldId,
        key: &SourceKey,
    ) -> StoreResult<()> {
        let slot = (project, key.clone());
        if self
            .work
            .hold_keys
            .get(&slot)
            .is_some_and(|held| *held != hold)
        {
            return Err(StoreError::Duplicate);
        }
        self.work.hold_keys.insert(slot, hold);
        Ok(())
    }

    async fn keyed_holds_by_member(
        &mut self,
        project: ProjectId,
        member: MemberId,
        prefix: &str,
    ) -> StoreResult<Vec<(ItemId, Hold, String)>> {
        let mut holds = Vec::new();
        for ((key_project, key), id) in &self.work.hold_keys {
            if *key_project != project || !key.as_str().starts_with(prefix) {
                continue;
            }
            if let Some((item, hold)) = self
                .work
                .item_parts
                .iter()
                .filter(|((p, _), _)| *p == project)
                .find_map(|((_, item), parts)| {
                    parts
                        .holds
                        .iter()
                        .find(|hold| hold.id == *id && hold.set_by == member)
                        .map(|hold| (*item, hold.clone()))
                })
            {
                holds.push((item, hold, key.as_str().to_owned()));
            }
        }
        holds.sort_by_key(|(_, hold, _)| std::cmp::Reverse((hold.set_at, hold.id)));
        Ok(holds)
    }

    async fn unkeyed_holds_by_member(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<Vec<Hold>> {
        Ok(self
            .work
            .item_parts
            .get(&(project, item))
            .into_iter()
            .flat_map(|parts| &parts.holds)
            .filter(|hold| {
                hold.set_by == member
                    && !self
                        .work
                        .hold_keys
                        .iter()
                        .any(|((p, _), id)| *p == project && *id == hold.id)
            })
            .cloned()
            .collect())
    }
}

#[async_trait]
impl ItemLinkRows for MemoryTx {
    async fn insert_link(&mut self, project: ProjectId, link: &Link) -> StoreResult<bool> {
        let stored = self.work.links.iter().any(|(p, known)| {
            *p == project && known.kind == link.kind && known.answers(link.from, link.to)
        });
        if stored {
            return Ok(false);
        }
        self.work.links.push((project, link.clone()));
        Ok(true)
    }

    async fn delete_link(&mut self, project: ProjectId, link: &Link) -> StoreResult<()> {
        self.work.links.retain(|(p, known)| {
            *p != project || (known.from, known.to, known.kind) != (link.from, link.to, link.kind)
        });
        Ok(())
    }

    async fn links_of(&mut self, project: ProjectId, item: ItemId) -> StoreResult<Vec<Link>> {
        Ok(self
            .work
            .links
            .iter()
            .filter(|(p, link)| *p == project && (link.from == item || link.to == item))
            .map(|(_, link)| link.clone())
            .collect())
    }
}

#[async_trait]
impl ItemKeyRows for MemoryTx {
    async fn item_by_import_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<ItemId>> {
        Ok(self.work.import_keys.get(&(project, key.clone())).copied())
    }

    async fn set_item_import_key(
        &mut self,
        project: ProjectId,
        id: ItemId,
        key: &SourceKey,
    ) -> StoreResult<()> {
        let slot = (project, key.clone());
        if self
            .work
            .import_keys
            .get(&slot)
            .is_some_and(|held| *held != id)
        {
            return Err(StoreError::Duplicate);
        }
        self.work
            .import_keys
            .retain(|(p, _), held| *p != project || *held != id);
        self.work.import_keys.insert(slot, id);
        Ok(())
    }

    async fn set_item_ref(
        &mut self,
        project: ProjectId,
        id: ItemId,
        reference: &ExternalRef,
    ) -> StoreResult<()> {
        let taken = self.work.items.iter().any(|((p, other), item)| {
            *p == project && *other != id && item.external_ref.as_ref() == Some(reference)
        });
        if taken {
            return Err(StoreError::Duplicate);
        }
        if let Some(item) = self.work.items.get_mut(&(project, id)) {
            item.external_ref = Some(reference.clone());
        }
        Ok(())
    }
}

#[async_trait]
impl EvidenceRows for MemoryTx {
    async fn insert_evidence(
        &mut self,
        project: ProjectId,
        evidence: &GivenEvidence,
    ) -> StoreResult<()> {
        let held = self.work.evidence.iter().any(|(p, kept)| {
            *p == project && kept.item == evidence.item && kept.digest == evidence.digest
        });
        if held {
            return Err(StoreError::Duplicate);
        }
        self.work.evidence.push((project, evidence.clone()));
        if let Some(parts) = self.work.item_parts.get_mut(&(project, evidence.item)) {
            parts.evidence.insert(evidence.digest.clone());
        }
        Ok(())
    }

    async fn attest_evidence(
        &mut self,
        project: ProjectId,
        evidence: &GivenEvidence,
    ) -> StoreResult<()> {
        let (_, kept) = self
            .work
            .evidence
            .iter_mut()
            .find(|(p, kept)| {
                *p == project && kept.item == evidence.item && kept.digest == evidence.digest
            })
            .ok_or_else(|| StoreError::Corrupt {
                what: "the evidence being attested is missing".to_owned(),
            })?;
        kept.by = evidence.by;
        kept.at = evidence.at;
        Ok(())
    }

    async fn evidence_given(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<GivenEvidence>> {
        let mut given: Vec<GivenEvidence> = self
            .work
            .evidence
            .iter()
            .filter(|(p, kept)| *p == project && kept.item == item)
            .map(|(_, kept)| kept.clone())
            .collect();
        given.sort_by_key(|kept| kept.at);
        Ok(given)
    }
}

#[async_trait]
impl ItemFacts for MemoryTx {
    async fn item_events(
        &mut self,
        project: ProjectId,
        item: ItemId,
        before: Option<EventId>,
        limit: usize,
    ) -> StoreResult<Vec<Event>> {
        Ok(self
            .work
            .events
            .iter()
            .rev()
            .filter(|e| e.project == project && before.is_none_or(|before| e.id < before))
            .filter(|e| e.kind.items().contains(&item))
            .take(limit)
            .cloned()
            .collect())
    }

    async fn pull_requests_of(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, Vec<ReportedPr>>> {
        let reported = |item: &ItemId| {
            let kinds: Vec<EventKind> = self
                .work
                .events
                .iter()
                .filter(|e| e.project == project && e.kind.items().contains(item))
                .filter(|e| PULL_REQUEST_EVENTS.contains(&e.kind.name()))
                .map(|e| e.kind.clone())
                .collect();
            pull_requests(&kinds)
        };
        Ok(items
            .iter()
            .map(|item| (*item, reported(item)))
            .filter(|(_, reported)| !reported.is_empty())
            .collect())
    }

    async fn last_changes_of(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, OffsetDateTime>> {
        let kept = (self.work.events.iter()).filter(|e| e.project == project && e.kind.kept());
        Ok(kept
            .flat_map(|e| e.kind.items().into_iter().map(|item| (item, e.at)))
            .filter(|(item, _)| items.contains(item))
            .collect())
    }

    async fn labels_of(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, BTreeSet<LabelName>>> {
        let of = |item: &ItemId| self.work.item_parts.get(&(project, *item));
        Ok(items
            .iter()
            .filter_map(|item| Some((*item, of(item)?.labels.clone())))
            .filter(|(_, labels)| !labels.is_empty())
            .collect())
    }

    async fn is_an_items_pull(&mut self, project: ProjectId, pr: &PrRef) -> StoreResult<bool> {
        let events = self.work.events.iter().filter(|e| e.project == project);
        let items = events.flat_map(|e| e.kind.items()).collect();
        let reported = self.pull_requests_of(project, &items).await?;
        Ok(reported.values().flatten().any(|pull| pull.pr == *pr))
    }

    async fn computed_links(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<ComputedLinks> {
        let pull_requests = self
            .pull_requests_of(project, &BTreeSet::from([item]))
            .await?
            .remove(&item)
            .unwrap_or_default();
        let footprints = self
            .work
            .footprints
            .iter()
            .filter(|((p, of, _), _)| *p == project && *of == item)
            .map(|(_, (footprint, _))| footprint.clone())
            .collect();
        Ok(ComputedLinks {
            pull_requests,
            footprints,
        })
    }
}

#[async_trait]
impl DependencyRows for MemoryTx {
    async fn dependencies(&mut self, project: ProjectId) -> StoreResult<Vec<Dependency>> {
        Ok(self
            .work
            .dependencies
            .iter()
            .filter(|((p, _, _), _)| *p == project)
            .map(|(_, edge)| *edge)
            .collect())
    }

    async fn save_dependency(&mut self, project: ProjectId, edge: &Dependency) -> StoreResult<()> {
        self.work
            .dependencies
            .insert((project, edge.item, edge.blocked_by), *edge);
        Ok(())
    }

    async fn delete_dependency(
        &mut self,
        project: ProjectId,
        item: ItemId,
        blocked_by: ItemId,
    ) -> StoreResult<()> {
        self.work.dependencies.remove(&(project, item, blocked_by));
        Ok(())
    }
}

#[async_trait]
impl ClaimRows for MemoryTx {
    async fn claim(&mut self, project: ProjectId, item: ItemId) -> StoreResult<Option<Claim>> {
        Ok(self.work.claims.get(&(project, item)).cloned())
    }

    async fn claims(&mut self, project: ProjectId) -> StoreResult<Vec<Claim>> {
        Ok(self
            .work
            .claims
            .iter()
            .filter(|((p, _), _)| *p == project)
            .map(|(_, claim)| claim.clone())
            .collect())
    }

    async fn save_claim(&mut self, project: ProjectId, claim: &Claim) -> StoreResult<()> {
        let waited_for_twice = self.work.claims.iter().any(|((p, item), other)| {
            *p == project
                && *item != claim.item
                && other
                    .pending
                    .keys()
                    .any(|area| claim.pending.contains_key(area))
        });
        if waited_for_twice {
            return Err(StoreError::Duplicate);
        }
        self.work
            .claims
            .insert((project, claim.item), claim.clone());
        Ok(())
    }

    async fn delete_claim(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()> {
        self.work.claims.remove(&(project, item));
        Ok(())
    }

    async fn pending_projects(&mut self) -> StoreResult<Vec<ProjectId>> {
        let projects: BTreeSet<ProjectId> = self
            .work
            .claims
            .iter()
            .filter(|((project, _), claim)| {
                !claim.pending.is_empty() && !self.work.is_closed(*project)
            })
            .map(|((project, _), _)| *project)
            .collect();
        Ok(projects.into_iter().collect())
    }

    async fn shared_paths(&mut self, project: ProjectId) -> StoreResult<Vec<SharedPath>> {
        Ok(self
            .work
            .shared
            .iter()
            .filter(|(p, _)| *p == project)
            .map(|(_, shared)| shared.clone())
            .collect())
    }

    async fn insert_shared_path(
        &mut self,
        project: ProjectId,
        shared: &SharedPath,
    ) -> StoreResult<()> {
        self.work.shared.insert((project, shared.clone()));
        Ok(())
    }

    async fn delete_shared_paths(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()> {
        self.work
            .shared
            .retain(|(p, shared)| !(*p == project && shared.claim == item));
        Ok(())
    }
}

#[async_trait]
impl RadarRows for MemoryTx {
    async fn footprints(&mut self, project: ProjectId) -> StoreResult<Vec<Footprint>> {
        count(&self.footprint_listings, project).await;
        Ok(self
            .work
            .footprints
            .iter()
            .filter(|((p, _, _), _)| *p == project)
            .map(|(_, (footprint, _))| footprint.clone())
            .collect())
    }

    async fn footprint(
        &mut self,
        project: ProjectId,
        item: ItemId,
        repo: &RepoId,
    ) -> StoreResult<Option<(Footprint, BTreeSet<RelPath>)>> {
        *self
            .footprint_reads
            .lock()
            .await
            .entry((project, item))
            .or_default() += 1;
        Ok(self
            .work
            .footprints
            .get(&(project, item, repo.clone()))
            .cloned())
    }

    async fn save_footprint(
        &mut self,
        project: ProjectId,
        footprint: &Footprint,
        paths: &BTreeSet<RelPath>,
    ) -> StoreResult<()> {
        let stored = Footprint {
            path_count: paths.len(),
            ..footprint.clone()
        };
        self.work.footprints.insert(
            (project, footprint.item, footprint.repo.clone()),
            (stored, paths.clone()),
        );
        Ok(())
    }

    async fn set_footprint_digest(
        &mut self,
        project: ProjectId,
        item: ItemId,
        repo: &RepoId,
        digest: &FootprintDigest,
    ) -> StoreResult<()> {
        if let Some((footprint, _)) = self.work.footprints.get_mut(&(project, item, repo.clone())) {
            footprint.digest = digest.clone();
        }
        Ok(())
    }

    async fn delete_footprint(
        &mut self,
        project: ProjectId,
        item: ItemId,
        repo: &RepoId,
    ) -> StoreResult<()> {
        self.work.footprints.remove(&(project, item, repo.clone()));
        Ok(())
    }

    async fn delete_footprints(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()> {
        self.work
            .footprints
            .retain(|(p, i, _), _| !(*p == project && *i == item));
        Ok(())
    }

    async fn footprint_entries(
        &mut self,
        project: ProjectId,
        repo: &RepoId,
        paths: &BTreeSet<RelPath>,
    ) -> StoreResult<Vec<FootprintEntry>> {
        Ok(self
            .work
            .footprints
            .iter()
            .filter(|((p, _, r), _)| *p == project && r == repo)
            .flat_map(|((_, item, _), (_, stored))| {
                stored
                    .intersection(paths)
                    .map(|path| FootprintEntry {
                        item: *item,
                        path: RepoPath {
                            repo: repo.clone(),
                            path: path.clone(),
                        },
                    })
                    .collect::<Vec<_>>()
            })
            .collect())
    }

    async fn overlaps(&mut self, project: ProjectId) -> StoreResult<Vec<Overlap>> {
        Ok(self
            .work
            .overlaps
            .iter()
            .filter(|((p, _), _)| *p == project)
            .map(|(_, overlap)| overlap.clone())
            .collect())
    }

    async fn save_overlap(&mut self, project: ProjectId, overlap: &Overlap) -> StoreResult<()> {
        self.work
            .overlaps
            .insert((project, overlap.key()), overlap.clone());
        Ok(())
    }

    async fn delete_overlap(&mut self, project: ProjectId, key: &OverlapKey) -> StoreResult<()> {
        self.work.overlaps.remove(&(project, key.clone()));
        Ok(())
    }

    async fn delete_overlaps_of(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()> {
        self.work
            .overlaps
            .retain(|(p, _), overlap| !(*p == project && overlap.involves(item)));
        Ok(())
    }
}

#[async_trait]
impl GrantRows for MemoryTx {
    async fn grants(&mut self, project: ProjectId) -> StoreResult<Vec<GrantRecord>> {
        Ok(self
            .work
            .grants
            .iter()
            .filter(|((p, _), _)| *p == project)
            .map(|(_, grant)| grant.clone())
            .collect())
    }

    async fn grant(&mut self, project: ProjectId, id: GrantId) -> StoreResult<Option<GrantRecord>> {
        Ok(self.work.grants.get(&(project, id)).cloned())
    }

    async fn insert_grant(&mut self, project: ProjectId, grant: &GrantRecord) -> StoreResult<()> {
        if self.work.grants.contains_key(&(project, grant.id)) {
            return Err(StoreError::Duplicate);
        }
        self.work.grants.insert((project, grant.id), grant.clone());
        Ok(())
    }

    async fn delete_grant(&mut self, project: ProjectId, id: GrantId) -> StoreResult<()> {
        self.work.grants.remove(&(project, id));
        Ok(())
    }

    async fn insert_grant_block(
        &mut self,
        project: ProjectId,
        block: &GrantBlock,
    ) -> StoreResult<()> {
        self.work
            .grant_blocks
            .entry((project, block_key(block)))
            .or_insert_with(|| block.clone());
        Ok(())
    }

    async fn grant_blocks(&mut self, project: ProjectId) -> StoreResult<Vec<GrantBlock>> {
        Ok(self
            .work
            .grant_blocks
            .iter()
            .filter(|((p, _), _)| *p == project)
            .map(|(_, block)| block.clone())
            .collect())
    }
}

#[async_trait]
impl ThreadRows for MemoryTx {
    async fn insert_thread(
        &mut self,
        project: ProjectId,
        thread: &ThreadRecord,
    ) -> StoreResult<()> {
        if self.work.threads.contains_key(&(project, thread.id)) {
            return Err(StoreError::Duplicate);
        }
        self.work
            .threads
            .insert((project, thread.id), thread.clone());
        Ok(())
    }

    async fn thread(
        &mut self,
        project: ProjectId,
        id: ThreadId,
    ) -> StoreResult<Option<ThreadRecord>> {
        Ok(self.work.threads.get(&(project, id)).cloned())
    }

    async fn thread_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<ThreadRecord>> {
        let id = self.work.thread_keys.get(&(project, key.clone()));
        Ok(id.and_then(|id| self.work.threads.get(&(project, *id)).cloned()))
    }

    async fn set_thread_source_key(
        &mut self,
        project: ProjectId,
        thread: ThreadId,
        key: &SourceKey,
    ) -> StoreResult<()> {
        let slot = (project, key.clone());
        if self
            .work
            .thread_keys
            .get(&slot)
            .is_some_and(|held| *held != thread)
        {
            return Err(StoreError::Duplicate);
        }
        self.work.thread_keys.insert(slot, thread);
        Ok(())
    }

    async fn insert_message(
        &mut self,
        project: ProjectId,
        message: &MessageRecord,
    ) -> StoreResult<()> {
        if self.work.messages.contains_key(&(project, message.id)) {
            return Err(StoreError::Duplicate);
        }
        self.work
            .messages
            .insert((project, message.id), message.clone());
        Ok(())
    }

    async fn message_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<MessageRecord>> {
        let id = self.work.message_keys.get(&(project, key.clone()));
        Ok(id.and_then(|id| self.work.messages.get(&(project, *id)).cloned()))
    }

    async fn set_message_source_key(
        &mut self,
        project: ProjectId,
        message: MessageId,
        key: &SourceKey,
    ) -> StoreResult<()> {
        let slot = (project, key.clone());
        let held = self.work.message_keys.get(&slot);
        if held.is_some_and(|held| *held != message) {
            return Err(StoreError::Duplicate);
        }
        self.work.message_keys.insert(slot, message);
        Ok(())
    }

    async fn message(
        &mut self,
        project: ProjectId,
        id: MessageId,
    ) -> StoreResult<Option<MessageRecord>> {
        Ok(self.work.messages.get(&(project, id)).cloned())
    }

    async fn messages(
        &mut self,
        project: ProjectId,
        thread: ThreadId,
    ) -> StoreResult<Vec<MessageRecord>> {
        *self
            .listings
            .lock()
            .await
            .entry((project, thread))
            .or_default() += 1;
        let mut messages: Vec<MessageRecord> = self
            .work
            .messages
            .iter()
            .filter(|((p, _), m)| *p == project && m.thread == thread)
            .map(|(_, m)| m.clone())
            .collect();
        messages.sort_by_key(|m| (m.created_at, m.id));
        Ok(messages)
    }

    async fn thread_summaries(
        &mut self,
        project: ProjectId,
        reader: MemberId,
        item: Option<ItemId>,
    ) -> StoreResult<Vec<ThreadSummary>> {
        let mut summaries: Vec<ThreadSummary> = self
            .work
            .threads
            .iter()
            .filter(|((p, _), t)| *p == project && item.is_none_or(|item| t.item == Some(item)))
            .map(|(_, thread)| {
                let mut messages: Vec<&MessageRecord> = self
                    .work
                    .messages
                    .iter()
                    .filter(|((p, _), m)| *p == project && m.thread == thread.id)
                    .map(|(_, m)| m)
                    .collect();
                messages.sort_by_key(|m| (m.created_at, m.id));
                let unread: Vec<&MessageRecord> = messages
                    .iter()
                    .copied()
                    .filter(|m| {
                        speaks_for(thread.author, m.author) != Some(reader)
                            && !self.work.reads.contains_key(&(project, reader, m.id))
                    })
                    .collect();
                let count = |of: &[&MessageRecord], yw: bool| {
                    let counted = of.iter().filter(|m| m.author.is_system() == yw).count();
                    u64::try_from(counted).unwrap_or(u64::MAX)
                };
                let newest_person =
                    |of: &[&MessageRecord]| of.iter().rev().find_map(|m| m.author.member());
                let highest = |of: &[&MessageRecord]| {
                    of.iter().map(|m| m.importance).max().unwrap_or_default()
                };
                ThreadSummary {
                    thread: thread.clone(),
                    messages: u64::try_from(messages.len()).unwrap_or(u64::MAX),
                    unread: u64::try_from(unread.len()).unwrap_or(u64::MAX),
                    unread_from_people: count(&unread, false),
                    unread_from_dibs: count(&unread, true),
                    from_people: count(&messages, false),
                    from_dibs: count(&messages, true),
                    last_from: newest_person(&messages),
                    last_unread_from: newest_person(&unread),
                    last_message_at: messages.iter().map(|m| m.created_at).max(),
                    last_message: messages.iter().map(|m| m.id).max(),
                    importance: highest(&messages),
                    unread_importance: highest(&unread),
                }
            })
            .collect();
        summaries.sort_by(|a, b| {
            let activity = |s: &ThreadSummary| {
                (
                    s.last_message_at.unwrap_or(s.thread.created_at),
                    s.thread.id,
                )
            };
            activity(b).cmp(&activity(a))
        });
        Ok(summaries)
    }

    async fn quiet_threads(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<Vec<ThreadActivity>> {
        Ok(self
            .work
            .threads
            .iter()
            .filter(|((p, _), _)| *p == project)
            .map(|(_, t)| ThreadActivity {
                thread: t.id,
                item: t.item,
                last_activity: self
                    .work
                    .messages
                    .iter()
                    .filter(|((p, _), m)| *p == project && m.thread == t.id)
                    .map(|(_, m)| m.created_at)
                    .max()
                    .unwrap_or(t.created_at),
            })
            .filter(|activity| activity.last_activity < before)
            .collect())
    }

    async fn delete_thread(&mut self, project: ProjectId, thread: ThreadId) -> StoreResult<u64> {
        let gone: BTreeSet<MessageId> = self
            .work
            .messages
            .iter()
            .filter(|((p, _), m)| *p == project && m.thread == thread)
            .map(|((_, id), _)| *id)
            .collect();
        let work = &mut self.work;
        work.messages
            .retain(|(p, id), _| !(*p == project && gone.contains(id)));
        work.message_keys
            .retain(|(p, _), id| !(*p == project && gone.contains(id)));
        work.reads
            .retain(|(p, _, id), _| !(*p == project && gone.contains(id)));
        work.acks
            .retain(|(p, id, _), _| !(*p == project && gone.contains(id)));
        work.wide_asks
            .retain(|(p, id), _| !(*p == project && gone.contains(id)));
        work.asked_grants
            .retain(|(p, id), _| !(*p == project && gone.contains(id)));
        work.escalations
            .retain(|(p, id), _| !(*p == project && gone.contains(id)));
        work.raised
            .retain(|(p, id), _| !(*p == project && gone.contains(id)));
        work.deliveries.retain(|(p, _, subject), _| {
            !(*p == project && matches!(subject, DeliverySubject::Message(id) if gone.contains(id)))
        });
        let told: BTreeSet<NotificationId> = work
            .notifications
            .iter()
            .filter(|((p, _), n)| *p == project && n.thread == thread)
            .map(|((_, id), _)| *id)
            .collect();
        work.sends
            .retain(|(p, id, _), _| !(*p == project && told.contains(id)));
        work.notifications
            .retain(|(p, id), _| !(*p == project && told.contains(id)));
        work.claim_threads.remove(&(project, thread));
        work.thread_keys
            .retain(|(p, _), id| !(*p == project && *id == thread));
        work.threads.remove(&(project, thread));
        Ok(u64::try_from(gone.len()).unwrap_or(u64::MAX))
    }

    async fn mark_read(
        &mut self,
        project: ProjectId,
        reader: MemberId,
        thread: ThreadId,
        at: OffsetDateTime,
    ) -> StoreResult<u64> {
        let Some(thread_author) = self.work.threads.get(&(project, thread)).map(|t| t.author)
        else {
            return Ok(0);
        };
        let ids: Vec<MessageId> = self
            .work
            .messages
            .iter()
            .filter(|((p, _), m)| {
                *p == project
                    && m.thread == thread
                    && speaks_for(thread_author, m.author) != Some(reader)
            })
            .map(|(_, m)| m.id)
            .collect();
        Ok(self.record_reads(project, reader, ids, at))
    }

    async fn mark_read_in(
        &mut self,
        project: ProjectId,
        reader: MemberId,
        threads: &BTreeSet<ThreadId>,
        written_by: WrittenBy,
        through: Option<MessageId>,
        at: OffsetDateTime,
    ) -> StoreResult<u64> {
        let ids: Vec<MessageId> = self
            .work
            .messages
            .iter()
            .filter(|((p, _), m)| *p == project && threads.contains(&m.thread))
            .filter(|(_, m)| !written_by.dibs_only() || m.author.is_system())
            .filter(|(_, m)| through.is_none_or(|through| m.id <= through))
            .filter(|(_, m)| {
                self.work
                    .threads
                    .get(&(project, m.thread))
                    .is_some_and(|t| speaks_for(t.author, m.author) != Some(reader))
            })
            .map(|(_, m)| m.id)
            .collect();
        Ok(self.record_reads(project, reader, ids, at))
    }
}

impl MemoryTx {
    /// Records each message as read by `reader` at `at`, unless they read it before; answers how
    /// many were new.
    fn record_reads(
        &mut self,
        project: ProjectId,
        reader: MemberId,
        ids: Vec<MessageId>,
        at: OffsetDateTime,
    ) -> u64 {
        let mut newly = 0;
        for id in ids {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                self.work.reads.entry((project, reader, id))
            {
                entry.insert(at);
                newly += 1;
            }
        }
        newly
    }
}

#[async_trait]
impl ClaimThreadRows for MemoryTx {
    async fn claim_thread(
        &mut self,
        project: ProjectId,
        claim: &ClaimInstance,
    ) -> StoreResult<Option<ClaimThread>> {
        Ok(self
            .work
            .claim_threads
            .iter()
            .find(|((p, _), link)| *p == project && link.claim == *claim)
            .map(|(_, link)| *link))
    }

    async fn insert_claim_thread(
        &mut self,
        project: ProjectId,
        link: &ClaimThread,
    ) -> StoreResult<()> {
        let taken = self.work.claim_threads.iter().any(|((p, t), known)| {
            *p == project && (*t == link.thread || known.claim == link.claim)
        });
        if taken {
            return Err(StoreError::Duplicate);
        }
        self.work
            .claim_threads
            .insert((project, link.thread), *link);
        Ok(())
    }

    async fn set_base_moved_told_at(
        &mut self,
        project: ProjectId,
        thread: ThreadId,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        if let Some(link) = self.work.claim_threads.get_mut(&(project, thread)) {
            link.base_moved_told_at = Some(at);
        }
        Ok(())
    }
}

#[async_trait]
impl AckRows for MemoryTx {
    async fn insert_ack(&mut self, project: ProjectId, ack: &Ack) -> StoreResult<()> {
        let key = (project, ack.message, ack.member);
        if self.work.acks.contains_key(&key) {
            return Err(StoreError::Duplicate);
        }
        self.work.acks.insert(key, *ack);
        Ok(())
    }

    async fn acks(&mut self, project: ProjectId, message: MessageId) -> StoreResult<Vec<Ack>> {
        let mut acks: Vec<Ack> = self
            .work
            .acks
            .iter()
            .filter(|((p, m, _), _)| *p == project && *m == message)
            .map(|(_, ack)| *ack)
            .collect();
        acks.sort_by_key(|ack| (ack.at, ack.member));
        Ok(acks)
    }

    async fn thread_acks(&mut self, project: ProjectId, thread: ThreadId) -> StoreResult<Vec<Ack>> {
        let mut acks: Vec<Ack> = self
            .work
            .acks
            .iter()
            .filter(|((p, message, _), _)| {
                *p == project
                    && self
                        .work
                        .messages
                        .get(&(project, *message))
                        .is_some_and(|m| m.thread == thread)
            })
            .map(|(_, ack)| *ack)
            .collect();
        acks.sort_by_key(|ack| (ack.at, ack.message, ack.member));
        Ok(acks)
    }

    async fn ack_requests(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<MessageRecord>> {
        let mut asked: Vec<MessageRecord> = self
            .work
            .messages
            .iter()
            .filter(|((p, id), m)| {
                let sender = self
                    .work
                    .threads
                    .get(&(project, m.thread))
                    .and_then(|t| speaks_for(t.author, m.author));
                *p == project
                    && m.ack_required
                    && sender != Some(member)
                    && !self.work.acks.contains_key(&(project, *id, member))
            })
            .map(|(_, m)| m.clone())
            .collect();
        asked.sort_by_key(|m| std::cmp::Reverse((m.created_at, m.id)));
        Ok(asked)
    }

    async fn reads_of(
        &mut self,
        project: ProjectId,
        message: MessageId,
    ) -> StoreResult<Vec<ReadMark>> {
        Ok(self
            .work
            .reads
            .iter()
            .filter(|((p, _, m), _)| *p == project && *m == message)
            .map(|((_, member, _), at)| ReadMark {
                member: *member,
                at: *at,
            })
            .collect())
    }
}

#[async_trait]
impl WideAskRows for MemoryTx {
    async fn insert_wide_ask(&mut self, project: ProjectId, ask: &WideAsk) -> StoreResult<()> {
        let key = (project, ask.message);
        if self.work.wide_asks.contains_key(&key) {
            return Err(StoreError::Duplicate);
        }
        if ask.acked_by_dibs.is_some() {
            return Err(StoreError::Backend(Box::new(std::io::Error::other(
                "a new announcement is not acknowledged by yw yet",
            ))));
        }
        let stored = StoredWideAsk {
            ask: ask.clone(),
            dibs_acked_at: None,
            settled_at: None,
            left_to_holder: false,
        };
        self.work.wide_asks.insert(key, stored);
        Ok(())
    }

    async fn wide_ask(
        &mut self,
        project: ProjectId,
        message: MessageId,
    ) -> StoreResult<Option<WideAsk>> {
        Ok(self
            .work
            .wide_asks
            .get(&(project, message))
            .map(|stored| stored.ask.clone()))
    }

    async fn open_wide_asks(&mut self, project: ProjectId) -> StoreResult<Vec<WideAsk>> {
        Ok(self
            .open_wide_asks_of(project)
            .map(|(_, stored)| stored.ask.clone())
            .collect())
    }

    async fn waiting_wide_asks(&mut self, project: ProjectId) -> StoreResult<Vec<WideAsk>> {
        Ok(self
            .open_wide_asks_of(project)
            .filter(|(_, stored)| stored.settled_at.is_none())
            .map(|(_, stored)| stored.ask.clone())
            .collect())
    }

    async fn open_wide_asks_with_time(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(WideAskRecord, OffsetDateTime)>> {
        Ok(self
            .open_wide_asks_of(project)
            .filter(|(_, stored)| stored.settled_at.is_none())
            .filter_map(|(message, stored)| {
                let sent = self.work.messages.get(&(project, message))?;
                let record = WideAskRecord {
                    ask: stored.ask.clone(),
                    left_to_holder: stored.left_to_holder,
                };
                Some((record, sent.created_at))
            })
            .collect())
    }

    async fn leave_wide_ask_to_holder(
        &mut self,
        project: ProjectId,
        message: MessageId,
    ) -> StoreResult<()> {
        if let Some(stored) = self.work.wide_asks.get_mut(&(project, message)) {
            stored.left_to_holder = true;
        }
        Ok(())
    }

    async fn settle_wide_ask(
        &mut self,
        project: ProjectId,
        message: MessageId,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        if let Some(stored) = self.work.wide_asks.get_mut(&(project, message))
            && stored.dibs_acked_at.is_none()
        {
            stored.settled_at.get_or_insert(at);
        }
        Ok(())
    }

    async fn mark_wide_ask_acked_by_dibs(
        &mut self,
        project: ProjectId,
        message: MessageId,
        at: OffsetDateTime,
        because: GrantDecision,
    ) -> StoreResult<()> {
        if !because.is_by_dibs() {
            return Err(StoreError::Backend(Box::new(std::io::Error::other(
                "an acknowledgement by yw names why yw gave it",
            ))));
        }
        if let Some(stored) = self.work.wide_asks.get_mut(&(project, message))
            && stored.dibs_acked_at.is_none()
            && stored.settled_at.is_none()
        {
            stored.ask.acked_by_dibs = Some(because);
            stored.dibs_acked_at = Some(at);
        }
        Ok(())
    }
}

impl MemoryTx {
    /// The project's announcements that neither their holder nor yw acknowledged, with the
    /// message that carries each, ordered by message.
    fn open_wide_asks_of(
        &self,
        project: ProjectId,
    ) -> impl Iterator<Item = (MessageId, &StoredWideAsk)> {
        self.work
            .wide_asks
            .iter()
            .filter(move |((p, message), stored)| {
                *p == project
                    && stored.dibs_acked_at.is_none()
                    && !self
                        .work
                        .acks
                        .contains_key(&(project, *message, stored.ask.to))
            })
            .map(|((_, message), stored)| (*message, stored))
    }
}

#[async_trait]
impl AskedGrantRows for MemoryTx {
    async fn insert_asked_grant(
        &mut self,
        project: ProjectId,
        asked: &AskedGrant,
    ) -> StoreResult<()> {
        let key = (project, asked.message);
        if self.work.asked_grants.contains_key(&key) {
            return Err(StoreError::Duplicate);
        }
        let stored = StoredAskedGrant {
            asked: asked.clone(),
            settled_at: None,
            left_to_holder: false,
        };
        self.work.asked_grants.insert(key, stored);
        Ok(())
    }

    async fn unanswered_asked_grants(
        &mut self,
        project: ProjectId,
        holder: MemberId,
    ) -> StoreResult<Vec<AskedGrantRecord>> {
        let unanswered = |asked: &AskedGrant| {
            let Some(asking) = self.work.messages.get(&(project, asked.message)) else {
                return false;
            };
            !self.work.messages.iter().any(|((p, _), message)| {
                *p == project && message.thread == asking.thread && message.author.is(asked.holder)
            })
        };
        Ok(self
            .work
            .asked_grants
            .iter()
            .filter(|((p, _), stored)| {
                *p == project
                    && stored.settled_at.is_none()
                    && stored.asked.holder == holder
                    && unanswered(&stored.asked)
            })
            .map(|(_, stored)| AskedGrantRecord {
                asked: stored.asked.clone(),
                left_to_holder: stored.left_to_holder,
            })
            .collect())
    }

    async fn unsettled_asked_grants(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(AskedGrantRecord, OffsetDateTime)>> {
        Ok(self
            .work
            .asked_grants
            .iter()
            .filter(|((p, _), stored)| *p == project && stored.settled_at.is_none())
            .filter_map(|((p, message), stored)| {
                let asking = self.work.messages.get(&(*p, *message))?;
                let record = AskedGrantRecord {
                    asked: stored.asked.clone(),
                    left_to_holder: stored.left_to_holder,
                };
                Some((record, asking.created_at))
            })
            .collect())
    }

    async fn leave_asked_grant_to_holder(
        &mut self,
        project: ProjectId,
        message: MessageId,
    ) -> StoreResult<()> {
        if let Some(stored) = self.work.asked_grants.get_mut(&(project, message)) {
            stored.left_to_holder = true;
        }
        Ok(())
    }

    async fn settle_asked_grant(
        &mut self,
        project: ProjectId,
        message: MessageId,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        if let Some(stored) = self.work.asked_grants.get_mut(&(project, message)) {
            stored.settled_at.get_or_insert(at);
        }
        Ok(())
    }

    async fn settle_asked_grants_for_item(
        &mut self,
        project: ProjectId,
        asked: &GrantAsk,
        holder: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        for ((p, _), stored) in &mut self.work.asked_grants {
            if *p == project && stored.asked.ask == *asked && stored.asked.holder == holder {
                stored.settled_at.get_or_insert(at);
            }
        }
        Ok(())
    }

    async fn settle_asked_grants_between(
        &mut self,
        project: ProjectId,
        asker: MemberId,
        holder: MemberId,
        area: &QualifiedArea,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        for ((p, _), stored) in &mut self.work.asked_grants {
            if *p == project
                && stored.asked.ask.asker == asker
                && stored.asked.holder == holder
                && stored.asked.ask.area == *area
            {
                stored.settled_at.get_or_insert(at);
            }
        }
        Ok(())
    }
}

#[async_trait]
impl EscalationRows for MemoryTx {
    async fn insert_escalation(
        &mut self,
        project: ProjectId,
        escalation: &EscalationRecord,
    ) -> StoreResult<()> {
        count(&self.escalation_writes, project).await;
        let key = (project, escalation.message);
        if self.work.escalations.contains_key(&key) {
            return Err(StoreError::Duplicate);
        }
        self.work.escalations.insert(key, escalation.clone());
        Ok(())
    }

    async fn open_escalations(&mut self, project: ProjectId) -> StoreResult<Vec<EscalationRecord>> {
        count(&self.escalation_listings, project).await;
        let mut found: Vec<EscalationRecord> = self
            .work
            .escalations
            .iter()
            .filter(|((p, message), e)| {
                let acks: Vec<Ack> = self
                    .work
                    .acks
                    .iter()
                    .filter(|((ap, am, _), _)| ap == p && am == message)
                    .map(|(_, ack)| *ack)
                    .collect();
                *p == project && settled_by(&e.arbiters, &acks).is_none()
            })
            .map(|(_, e)| e.clone())
            .collect();
        found.sort_by_key(|e| std::cmp::Reverse((e.created_at, e.message)));
        Ok(found)
    }

    async fn add_escalation_tie(
        &mut self,
        project: ProjectId,
        message: MessageId,
        tie: [ItemId; 2],
    ) -> StoreResult<()> {
        count(&self.escalation_writes, project).await;
        if let Some(escalation) = self.work.escalations.get_mut(&(project, message)) {
            escalation.ties.insert(tie);
        }
        Ok(())
    }
}

#[async_trait]
impl SlotRows for MemoryTx {
    async fn slot_board(&mut self, project: ProjectId) -> StoreResult<SlotBoard> {
        Ok(self.work.slots.get(&project).cloned().unwrap_or_default())
    }

    async fn put_slot_board(&mut self, project: ProjectId, board: &SlotBoard) -> StoreResult<()> {
        let mut board = board.clone();
        board.holds.sort_by(|a, b| a.slot.cmp(&b.slot));
        board.offers.sort_by(|a, b| a.slot.cmp(&b.slot));
        board.waiters.sort_by_key(|w| (w.since, w.id));
        let unique_slots = |slots: Vec<&yw_domain::slot::SlotName>| {
            slots.windows(2).all(|pair| pair[0] != pair[1])
        };
        let mut places: Vec<_> = board.waiters.iter().map(|w| (w.member, &w.slot)).collect();
        places.sort();
        let mut ids: Vec<_> = board.waiters.iter().map(|w| w.id).collect();
        ids.sort();
        let unique = unique_slots(board.holds.iter().map(|h| &h.slot).collect())
            && unique_slots(board.offers.iter().map(|o| &o.slot).collect())
            && places.windows(2).all(|pair| pair[0] != pair[1])
            && ids.windows(2).all(|pair| pair[0] != pair[1]);
        if !unique {
            return Err(StoreError::Duplicate);
        }
        if board.is_empty() {
            self.work.slots.remove(&project);
        } else {
            self.work.slots.insert(project, board);
        }
        Ok(())
    }

    async fn busy_slot_projects(&mut self) -> StoreResult<Vec<ProjectId>> {
        Ok(self
            .work
            .slots
            .keys()
            .copied()
            .filter(|project| !self.work.is_closed(*project))
            .collect())
    }
}

#[async_trait]
impl WorktreeRows for MemoryTx {
    async fn worktree_pool(
        &mut self,
        project: ProjectId,
        key: &PoolKey,
    ) -> StoreResult<WorktreePool> {
        Ok(self
            .work
            .worktrees
            .get(&(project, key.clone()))
            .cloned()
            .unwrap_or_else(|| WorktreePool::empty(key.clone())))
    }

    async fn worktree_pools(&mut self, project: ProjectId) -> StoreResult<Vec<WorktreePool>> {
        Ok(self
            .work
            .worktrees
            .iter()
            .filter(|((p, _), _)| *p == project)
            .map(|(_, pool)| pool.clone())
            .collect())
    }

    async fn put_worktree_pool(
        &mut self,
        project: ProjectId,
        pool: &WorktreePool,
    ) -> StoreResult<()> {
        let key = (project, pool.key().clone());
        if pool.is_empty() {
            self.work.worktrees.remove(&key);
        } else {
            self.work.worktrees.insert(key, pool.clone());
        }
        Ok(())
    }

    async fn busy_worktree_pools(&mut self) -> StoreResult<Vec<(ProjectId, PoolKey)>> {
        Ok(self
            .work
            .worktrees
            .keys()
            .filter(|(project, _)| !self.work.is_closed(*project))
            .cloned()
            .collect())
    }
}

#[async_trait]
impl DeliveryRows for MemoryTx {
    async fn insert_delivery(
        &mut self,
        project: ProjectId,
        delivery: &Delivery,
    ) -> StoreResult<()> {
        let key = (project, delivery.member, delivery.subject.clone());
        if self.work.deliveries.contains_key(&key) {
            return Err(StoreError::Duplicate);
        }
        self.work.deliveries.insert(key, delivery.clone());
        Ok(())
    }

    async fn delivery(
        &mut self,
        project: ProjectId,
        member: MemberId,
        subject: &DeliverySubject,
    ) -> StoreResult<Option<Delivery>> {
        Ok(self
            .work
            .deliveries
            .get(&(project, member, subject.clone()))
            .cloned())
    }

    async fn deliveries(
        &mut self,
        project: ProjectId,
        member: MemberId,
        subjects: &[DeliverySubject],
    ) -> StoreResult<Vec<Delivery>> {
        Ok(subjects
            .iter()
            .filter_map(|subject| {
                self.work
                    .deliveries
                    .get(&(project, member, subject.clone()))
                    .cloned()
            })
            .collect())
    }
}

#[async_trait]
impl RaisedRows for MemoryTx {
    async fn insert_raised(
        &mut self,
        project: ProjectId,
        member: MemberId,
        message: MessageId,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        if self.work.raised.contains_key(&(project, message)) {
            return Err(StoreError::Duplicate);
        }
        self.work.raised.insert((project, message), (member, at));
        Ok(())
    }

    async fn raised_since(
        &mut self,
        project: ProjectId,
        member: MemberId,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<OffsetDateTime>> {
        let mut times: Vec<OffsetDateTime> = self
            .work
            .raised
            .iter()
            .filter(|((p, _), (m, at))| *p == project && *m == member && *at >= since)
            .map(|(_, (_, at))| *at)
            .collect();
        times.sort_unstable();
        Ok(times)
    }
}

impl MemoryTx {
    /// The pending sends of pending notifications due at `now`, each with the member their
    /// notification tells.
    fn due_sends(
        &self,
        now: OffsetDateTime,
    ) -> impl Iterator<Item = (ProjectId, MemberId, &SendRecord)> {
        self.work
            .sends
            .iter()
            .filter(move |(_, send)| {
                send.state == SendState::Pending && send.next_attempt_at <= now
            })
            .filter_map(|((p, id, _), send)| {
                self.work
                    .notifications
                    .get(&(*p, *id))
                    .filter(|n| n.state == NotificationState::Pending)
                    .map(|n| (*p, n.member, send))
            })
    }

    /// The ids of the member's notifications.
    fn notifications_of(&self, project: ProjectId, member: MemberId) -> BTreeSet<NotificationId> {
        self.work
            .notifications
            .iter()
            .filter(|((p, _), n)| *p == project && n.member == member)
            .map(|((_, id), _)| *id)
            .collect()
    }
}

#[async_trait]
impl NotifyRows for MemoryTx {
    async fn raised_messages(
        &mut self,
        project: ProjectId,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> StoreResult<Vec<RaisedMessage>> {
        let mut found: Vec<RaisedMessage> = self
            .work
            .messages
            .iter()
            .filter(|((p, _), m)| {
                *p == project
                    && matches!(m.importance, Importance::High | Importance::Urgent)
                    && from <= m.created_at
                    && m.created_at < to
            })
            .filter_map(|((p, id), m)| {
                let thread = self.work.threads.get(&(*p, m.thread))?;
                Some(RaisedMessage {
                    message: m.clone(),
                    thread: thread.clone(),
                    asks_grant: self.work.asked_grants.contains_key(&(*p, *id)),
                    escalation_arbiters: self
                        .work
                        .escalations
                        .get(&(*p, *id))
                        .map(|e| e.arbiters.clone()),
                })
            })
            .collect();
        found.sort_by_key(|raised| (raised.message.created_at, raised.message.id));
        Ok(found)
    }

    async fn notify_projects(&mut self) -> StoreResult<Vec<ProjectId>> {
        let projects: BTreeSet<ProjectId> = self
            .work
            .channels
            .iter()
            .filter(|((p, _, _), c)| {
                matches!(c.state, ChannelState::Confirmed { .. }) && !self.work.is_closed(*p)
            })
            .map(|((p, _, _), _)| *p)
            .collect();
        Ok(projects.into_iter().collect())
    }

    async fn put_channel(
        &mut self,
        project: ProjectId,
        channel: &ChannelRecord,
    ) -> StoreResult<()> {
        let key = (project, channel.member, channel.kind);
        if let ChannelState::Pending { code, .. } = &channel.state {
            let taken = self.work.channels.iter().any(|(other, c)| {
                *other != key
                    && matches!(&c.state, ChannelState::Pending { code: theirs, .. } if theirs == code)
            });
            if taken {
                return Err(StoreError::Duplicate);
            }
        }
        if self
            .work
            .channels
            .get(&key)
            .is_some_and(|previous| link_of(previous) != link_of(channel))
        {
            self.work
                .remove_question_opt_in(project, channel.member, channel.kind);
        }
        self.work.channels.insert(key, channel.clone());
        Ok(())
    }

    async fn channels_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<ChannelRecord>> {
        let mut found: Vec<ChannelRecord> = self
            .work
            .channels
            .iter()
            .filter(|((p, m, _), _)| *p == project && *m == member)
            .map(|(_, c)| c.clone())
            .collect();
        found.sort_by_key(|c| c.kind.key());
        Ok(found)
    }

    async fn channels_signing_in(
        &mut self,
        mailbox: &MailAddress,
    ) -> StoreResult<Vec<InProject<ChannelRecord>>> {
        let is_theirs = |state: &ChannelState| {
            matches!(state, ChannelState::Confirmed { address, signs_in: true, .. }
                if MailAddress::parse(address.as_str()).is_ok_and(|a| a.is_same_mailbox(mailbox)))
        };
        let moved = |project: &ProjectId| {
            self.work
                .projects
                .get(project)
                .is_some_and(|p| p.moved.is_some())
        };
        Ok(self
            .work
            .channels
            .iter()
            .filter(|((project, _, _), channel)| is_theirs(&channel.state) && !moved(project))
            .map(|((project, _, _), channel)| InProject {
                project: *project,
                record: channel.clone(),
            })
            .collect())
    }

    async fn delete_channel(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<bool> {
        self.work.remove_question_opt_in(project, member, kind);
        Ok(self
            .work
            .channels
            .remove(&(project, member, kind))
            .is_some())
    }

    async fn delete_channels_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<u64> {
        self.work
            .remove_question_opt_in(project, member, ChannelKind::Email);
        self.work
            .remove_question_opt_in(project, member, ChannelKind::Telegram);
        let before = self.work.channels.len();
        self.work
            .channels
            .retain(|(p, m, _), _| !(*p == project && *m == member));
        self.work
            .codes_drawn
            .retain(|(p, m, _), _| !(*p == project && *m == member));
        Ok(u64::try_from(before - self.work.channels.len()).unwrap_or(u64::MAX))
    }

    async fn code_drawn_at(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<Option<OffsetDateTime>> {
        Ok(self.work.codes_drawn.get(&(project, member, kind)).copied())
    }

    async fn record_code_drawn(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        self.work.codes_drawn.insert((project, member, kind), at);
        Ok(())
    }

    async fn forget_code_drawn(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<bool> {
        Ok(self
            .work
            .codes_drawn
            .remove(&(project, member, kind))
            .is_some())
    }

    async fn members_confirmed_since(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(MemberId, OffsetDateTime)>> {
        let mut since: BTreeMap<MemberId, OffsetDateTime> = BTreeMap::new();
        for ((p, m, _), channel) in &self.work.channels {
            if let (true, ChannelState::Confirmed { at, .. }) = (*p == project, &channel.state) {
                since
                    .entry(*m)
                    .and_modify(|earliest| *earliest = (*earliest).min(*at))
                    .or_insert(*at);
            }
        }
        Ok(since.into_iter().collect())
    }

    async fn pending_link_by_code_any_project(
        &mut self,
        code: &TokenHash,
    ) -> StoreResult<Option<InProject<ChannelRecord>>> {
        Ok(self
            .work
            .channels
            .iter()
            .find(|((p, _, kind), c)| {
                *kind == ChannelKind::Telegram
                    && matches!(&c.state, ChannelState::Pending { code: theirs, .. } if theirs == code)
                    && !self.work.is_closed(*p)
            })
            .map(|((p, _, _), c)| InProject {
                project: *p,
                record: c.clone(),
            }))
    }

    async fn unexpired_link_pending_any_project(
        &mut self,
        now: OffsetDateTime,
    ) -> StoreResult<bool> {
        Ok(self.work.channels.iter().any(|((p, _, kind), c)| {
            *kind == ChannelKind::Telegram
                && matches!(c.state, ChannelState::Pending { expires_at, .. } if expires_at > now)
                && !self.work.is_closed(*p)
        }))
    }

    async fn delete_expired_pending_channels(
        &mut self,
        project: ProjectId,
        now: OffsetDateTime,
    ) -> StoreResult<u64> {
        let before = self.work.channels.len();
        self.work.channels.retain(|(p, _, _), c| {
            !(*p == project
                && matches!(c.state, ChannelState::Pending { expires_at, .. } if expires_at <= now))
        });
        Ok(u64::try_from(before - self.work.channels.len()).unwrap_or(u64::MAX))
    }

    async fn run_question_opt_ins(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(MemberId, ChannelKind)>> {
        if self.work.is_closed(project) {
            return Ok(Vec::new());
        }
        let mut enabled: Vec<_> = self
            .work
            .run_question_opt_ins
            .iter()
            .filter(|(p, _, _)| *p == project)
            .map(|(_, m, k)| (*m, *k))
            .collect();
        enabled.sort_by_key(|(member, kind)| (*member, kind.key()));
        Ok(enabled)
    }

    async fn set_run_question_opt_in(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        enabled: bool,
    ) -> StoreResult<bool> {
        let key = (project, member, kind);
        if !RunQuestionDelivery::supports(kind) {
            return Ok(false);
        }
        if enabled {
            let confirmed = self
                .work
                .channels
                .get(&key)
                .is_some_and(|channel| matches!(channel.state, ChannelState::Confirmed { .. }));
            let active = self
                .work
                .members
                .get(&(project, member))
                .is_some_and(|record| record.removed_at.is_none());
            Ok(confirmed
                && active
                && !self.work.is_closed(project)
                && self.work.run_question_opt_ins.insert(key))
        } else {
            Ok(self.work.remove_question_opt_in(project, member, kind))
        }
    }

    async fn run_question_delivery(
        &mut self,
        project: ProjectId,
        member: MemberId,
        hold: HoldId,
        kind: ChannelKind,
    ) -> StoreResult<Option<RunQuestionDelivery>> {
        if self.work.is_closed(project) {
            return Ok(None);
        }
        Ok(self
            .work
            .run_question_deliveries
            .get(&(project, member, hold, kind))
            .cloned())
    }

    async fn put_run_question_delivery(
        &mut self,
        project: ProjectId,
        record: &RunQuestionDelivery,
    ) -> StoreResult<bool> {
        let channel = (project, record.member, record.kind);
        if !RunQuestionDelivery::supports(record.kind)
            || record.message.is_some_and(|sent| {
                sent.id == 0 || !record.sent || record.kind != ChannelKind::Telegram
            })
            || self.work.is_closed(project)
            || !self.work.run_question_opt_ins.contains(&channel)
            || !matches!(self.work.channels.get(&channel).map(|row|&row.state),
                Some(ChannelState::Confirmed{at,..}) if *at == record.confirmed_at)
        {
            return Ok(false);
        }
        let scope = SourceKey::run_question_member_scope(record.member);
        let held = self.work.hold_keys.iter().any(|((p, k), id)| {
            *p == project && *id == record.hold && k.as_str().starts_with(&scope)
        }) && self
            .work
            .item_parts
            .iter()
            .filter(|((p, _), _)| *p == project)
            .any(|(_, parts)| {
                parts.holds.iter().any(|hold| {
                    hold.id == record.hold
                        && hold.set_by == record.member
                        && matches!(hold.kind, HoldKind::NeedsPerson(_))
                })
            });
        if !held {
            return Ok(false);
        }
        let key = (project, record.member, record.hold, record.kind);
        if self
            .work
            .run_question_deliveries
            .get(&key)
            .is_some_and(|saved| {
                saved.sent
                    || saved.attempts > record.attempts
                    || saved.confirmed_at != record.confirmed_at
                    || saved == record
            })
        {
            return Ok(false);
        }
        if record.message.is_some()
            && self
                .work
                .run_question_deliveries
                .iter()
                .any(|((p, member, hold, kind), saved)| {
                    *p == project
                        && *member == record.member
                        && *hold != record.hold
                        && *kind == record.kind
                        && saved.confirmed_at == record.confirmed_at
                        && saved.message == record.message
                })
        {
            return Err(StoreError::Duplicate);
        }
        if record.sent {
            self.work.run_question_send_times.push((
                project,
                record.member,
                record.kind,
                record.next_try,
            ));
        }
        self.work
            .run_question_deliveries
            .insert(key, record.clone());
        Ok(true)
    }

    async fn run_question_telegram_reply(
        &mut self,
        project: ProjectId,
        member: MemberId,
        confirmed_at: OffsetDateTime,
        message: BotMessage,
    ) -> StoreResult<Option<RunQuestionDelivery>> {
        if self.work.is_closed(project) {
            return Ok(None);
        }
        Ok(self
            .work
            .run_question_deliveries
            .iter()
            .find(|((p, m, _, k), delivery)| {
                *p == project
                    && *m == member
                    && *k == ChannelKind::Telegram
                    && delivery.sent
                    && delivery.confirmed_at == confirmed_at
                    && delivery.message == Some(message)
            })
            .map(|(_, delivery)| delivery.clone()))
    }

    async fn run_question_telegram_pending_any_project(&mut self) -> StoreResult<bool> {
        Ok(self
            .work
            .run_question_deliveries
            .iter()
            .any(|((project, _, _, kind), delivery)| {
                *kind == ChannelKind::Telegram
                    && delivery.sent
                    && delivery.message.is_some()
                    && !self.work.is_closed(*project)
            }))
    }

    async fn insert_notification(
        &mut self,
        project: ProjectId,
        notification: &NotificationRecord,
    ) -> StoreResult<bool> {
        let held = self.work.notifications.iter().any(|((p, _), n)| {
            *p == project && n.member == notification.member && n.subject == notification.subject
        });
        if held {
            return Ok(false);
        }
        let key = (project, notification.id);
        if self.work.notifications.contains_key(&key) {
            return Err(StoreError::Duplicate);
        }
        self.work.notifications.insert(key, notification.clone());
        Ok(true)
    }

    async fn notification(
        &mut self,
        project: ProjectId,
        id: NotificationId,
    ) -> StoreResult<Option<NotificationRecord>> {
        Ok(self.work.notifications.get(&(project, id)).cloned())
    }

    async fn has_notification(
        &mut self,
        project: ProjectId,
        member: MemberId,
        subject: NotifySubject,
    ) -> StoreResult<bool> {
        Ok(self
            .work
            .notifications
            .iter()
            .any(|((p, _), n)| *p == project && n.member == member && n.subject == subject))
    }

    async fn pending_notifications(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<NotificationRecord>> {
        let mut found: Vec<NotificationRecord> = self
            .work
            .notifications
            .iter()
            .filter(|((p, _), n)| *p == project && n.state == NotificationState::Pending)
            .map(|(_, n)| n.clone())
            .collect();
        found.sort_by_key(|n| (n.created_at, n.id));
        Ok(found)
    }

    async fn set_notification_state(
        &mut self,
        project: ProjectId,
        id: NotificationId,
        state: NotificationState,
    ) -> StoreResult<bool> {
        let Some(notification) = self.work.notifications.get_mut(&(project, id)) else {
            return Ok(false);
        };
        notification.state = state;
        if state != NotificationState::Pending {
            self.work.sends.retain(|(p, n, _), send| {
                !(*p == project && *n == id && send.state == SendState::Pending)
            });
        }
        Ok(true)
    }

    async fn delete_settled_notifications_before(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<u64> {
        self.work
            .run_question_send_times
            .retain(|(p, _, _, at)| *p != project || *at >= before);

        let gone: BTreeSet<NotificationId> =
            self.work
                .notifications
                .iter()
                .filter(|((p, _), n)| {
                    *p == project
                        && match n.state {
                            NotificationState::Pending => false,
                            NotificationState::Withdrawn { at }
                            | NotificationState::Done { at } => at < before,
                        }
                })
                .map(|((_, id), _)| *id)
                .collect();
        self.work
            .sends
            .retain(|(p, id, _), _| !(*p == project && gone.contains(id)));
        self.work
            .notifications
            .retain(|(p, id), _| !(*p == project && gone.contains(id)));
        Ok(u64::try_from(gone.len()).unwrap_or(u64::MAX))
    }

    async fn insert_send(&mut self, project: ProjectId, send: &SendRecord) -> StoreResult<bool> {
        let key = (project, send.notification, send.kind);
        if self.work.sends.contains_key(&key) {
            return Ok(false);
        }
        self.work.sends.insert(key, send.clone());
        Ok(true)
    }

    async fn sends_of(
        &mut self,
        project: ProjectId,
        notification: NotificationId,
    ) -> StoreResult<Vec<SendRecord>> {
        let mut found: Vec<SendRecord> = self
            .work
            .sends
            .iter()
            .filter(|((p, n, _), _)| *p == project && *n == notification)
            .map(|(_, send)| send.clone())
            .collect();
        found.sort_by_key(|send| send.kind.key());
        Ok(found)
    }

    async fn due_send_groups_any_project(
        &mut self,
        now: OffsetDateTime,
        limit: usize,
    ) -> StoreResult<Vec<SendGroup>> {
        let mut earliest: BTreeMap<SendGroup, OffsetDateTime> = BTreeMap::new();
        for (project, member, send) in self
            .due_sends(now)
            .filter(|(project, _, _)| !self.work.is_closed(*project))
        {
            let group = SendGroup {
                project,
                member,
                kind: send.kind,
            };
            earliest
                .entry(group)
                .and_modify(|at| *at = (*at).min(send.next_attempt_at))
                .or_insert(send.next_attempt_at);
        }
        let mut groups: Vec<(OffsetDateTime, SendGroup)> = earliest
            .into_iter()
            .map(|(group, at)| (at, group))
            .collect();
        groups.sort_by_key(|(at, group)| (*at, group.project, group.member, group.kind.key()));
        Ok(groups
            .into_iter()
            .take(limit)
            .map(|(_, group)| group)
            .collect())
    }

    async fn due_sends_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        now: OffsetDateTime,
    ) -> StoreResult<Vec<DueSend>> {
        let mut found: Vec<DueSend> = self
            .due_sends(now)
            .filter(|(p, m, send)| *p == project && *m == member && send.kind == kind)
            .filter_map(|(p, _, send)| {
                let notification = self.work.notifications.get(&(p, send.notification))?;
                let thread = self.work.threads.get(&(p, notification.thread))?;
                Some(DueSend {
                    send: send.clone(),
                    notification: notification.clone(),
                    thread: thread.clone(),
                })
            })
            .collect();
        found.sort_by_key(|due| (due.send.next_attempt_at, due.send.notification));
        Ok(found)
    }

    async fn update_send(&mut self, project: ProjectId, send: &SendRecord) -> StoreResult<bool> {
        let Some(stored) = self
            .work
            .sends
            .get_mut(&(project, send.notification, send.kind))
        else {
            return Ok(false);
        };
        stored.state = send.state.clone();
        stored.attempts = send.attempts;
        stored.next_attempt_at = send.next_attempt_at;
        Ok(true)
    }

    async fn delete_send(
        &mut self,
        project: ProjectId,
        notification: NotificationId,
        kind: ChannelKind,
    ) -> StoreResult<()> {
        self.work.sends.remove(&(project, notification, kind));
        Ok(())
    }

    async fn sent_batches_since(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<OffsetDateTime>> {
        let theirs = self.notifications_of(project, member);
        let mut batches: BTreeMap<BatchId, OffsetDateTime> = BTreeMap::new();
        for ((p, n, k), send) in &self.work.sends {
            if let (true, SendState::Sent { at, batch }) = (
                *p == project && *k == kind && theirs.contains(n),
                &send.state,
            ) && *at >= since
            {
                batches
                    .entry(*batch)
                    .and_modify(|first| *first = (*first).min(*at))
                    .or_insert(*at);
            }
        }
        let mut times: Vec<OffsetDateTime> = batches.into_values().collect();
        times.extend(
            self.work
                .run_question_send_times
                .iter()
                .filter(|(p, m, k, at)| (*p, *m, *k) == (project, member, kind) && *at >= since)
                .map(|(_, _, _, at)| *at),
        );
        times.sort_unstable();
        Ok(times)
    }

    async fn delete_pending_sends_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<u64> {
        let theirs = self.notifications_of(project, member);
        let before = self.work.sends.len();
        self.work.sends.retain(|(p, n, k), send| {
            !(*p == project && *k == kind && theirs.contains(n) && send.state == SendState::Pending)
        });
        Ok(u64::try_from(before - self.work.sends.len()).unwrap_or(u64::MAX))
    }
}

#[async_trait]
impl EventRows for MemoryTx {
    async fn append_event(
        &mut self,
        project: ProjectId,
        at: OffsetDateTime,
        kind: &EventKind,
    ) -> StoreResult<EventId> {
        self.work.last_event += 1;
        let id = EventId(self.work.last_event);
        self.work.events.push(Event {
            id,
            project,
            at,
            kind: kind.clone(),
        });
        Ok(id)
    }

    async fn events_after(
        &mut self,
        project: ProjectId,
        after: Option<EventId>,
        limit: usize,
    ) -> StoreResult<Vec<Event>> {
        Ok(self
            .work
            .events
            .iter()
            .filter(|e| e.project == project && after.is_none_or(|after| e.id > after))
            .take(limit)
            .cloned()
            .collect())
    }

    async fn latest_event(&mut self, project: ProjectId) -> StoreResult<Option<EventId>> {
        Ok(self
            .work
            .events
            .iter()
            .rev()
            .find(|e| e.project == project)
            .map(|e| e.id))
    }

    async fn delete_events_before(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<PrunedEvents> {
        let gone: Vec<EventId> = self
            .work
            .events
            .iter()
            .filter(|e| e.project == project && e.at < before && !e.kind.kept())
            .map(|e| e.id)
            .collect();
        self.work
            .events
            .retain(|e| !(e.project == project && e.at < before && !e.kind.kept()));
        let through = gone.iter().max().copied();
        if let Some(through) = through {
            let mark = self.work.pruned_through.entry(project).or_insert(through);
            *mark = (*mark).max(through);
        }
        Ok(PrunedEvents {
            count: u64::try_from(gone.len()).unwrap_or(u64::MAX),
            through,
        })
    }

    async fn events_pruned_through(&mut self, project: ProjectId) -> StoreResult<Option<EventId>> {
        Ok(self.work.pruned_through.get(&project).copied())
    }

    async fn item_times(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, ItemTimes>> {
        let mut times: BTreeMap<ItemId, ItemTimes> = BTreeMap::new();
        let events = self.work.events.iter();
        for event in events.filter(|e| e.project == project && e.kind.kept()) {
            let completed = event.kind.completion().map(|_| event.at);
            for item in event.kind.items() {
                if !items.contains(&item) {
                    continue;
                }
                let last = times.entry(item).or_insert(ItemTimes {
                    changed_at: event.at,
                    completed_at: None,
                });
                last.changed_at = last.changed_at.max(event.at);
                last.completed_at = last.completed_at.max(completed);
            }
        }
        Ok(times)
    }

    async fn completions_since(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
        limit: usize,
    ) -> StoreResult<Vec<CompletionRecord>> {
        let mut found: Vec<(EventId, CompletionRecord)> = self
            .work
            .events
            .iter()
            .filter(|e| e.project == project && e.at >= since)
            .filter_map(|e| {
                let (item, member) = e.kind.completion()?;
                let record = CompletionRecord {
                    item,
                    member,
                    at: e.at,
                };
                Some((e.id, record))
            })
            .collect();
        found.sort_by(|(a_id, a), (b_id, b)| (b.at, b_id).cmp(&(a.at, a_id)));
        found.truncate(limit);
        Ok(found.into_iter().map(|(_, record)| record).collect())
    }

    async fn completions_left_to_a_person(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<CompletionRecord>> {
        let mut found = self
            .completions_since(project, OffsetDateTime::UNIX_EPOCH, usize::MAX)
            .await?;
        let mut seen = BTreeSet::new();
        found.retain(|completion| {
            let key = (project, completion.item);
            let done = (self.work.items.get(&key)).is_some_and(|i| i.status == ItemStatus::Done);
            let parts = self.work.item_parts.get(&key);
            let waits = parts.is_some_and(|parts| parts.qa_hold().is_some());
            done && waits && seen.insert(completion.item)
        });
        Ok(found)
    }

    async fn events_of_kinds(
        &mut self,
        project: ProjectId,
        names: &[&str],
        (from, to): (OffsetDateTime, OffsetDateTime),
        after: Option<EventId>,
        limit: usize,
    ) -> StoreResult<Vec<Event>> {
        Ok(self
            .work
            .events
            .iter()
            .filter(|e| {
                e.project == project
                    && after.is_none_or(|after| e.id > after)
                    && from <= e.at
                    && e.at < to
                    && names.contains(&e.kind.name())
            })
            .take(limit)
            .cloned()
            .collect())
    }
}

#[async_trait]
impl ReportRows for MemoryTx {
    async fn hook_report(
        &mut self,
        project: ProjectId,
        member: MemberId,
        machine: &MachineId,
        day: ReportDay,
    ) -> StoreResult<Option<DayCounts>> {
        Ok(self
            .work
            .hook_reports
            .get(&(project, day, member, machine.clone()))
            .map(|(_, counts)| counts.clone()))
    }

    async fn save_hook_report(
        &mut self,
        project: ProjectId,
        report: &HookReport,
    ) -> StoreResult<()> {
        self.work.hook_reports.insert(
            (
                project,
                report.report.day,
                report.member,
                report.machine.clone(),
            ),
            (report.host.clone(), report.report.counts.clone()),
        );
        Ok(())
    }

    async fn hook_reports(
        &mut self,
        project: ProjectId,
        from: ReportDay,
        to: ReportDay,
    ) -> StoreResult<Vec<HookReport>> {
        Ok(self
            .work
            .hook_reports
            .iter()
            .filter(|((p, day, _, _), _)| *p == project && from <= *day && *day <= to)
            .map(|((_, day, member, machine), (host, counts))| HookReport {
                member: *member,
                machine: machine.clone(),
                host: host.clone(),
                report: DayReport {
                    day: *day,
                    counts: counts.clone(),
                },
            })
            .collect())
    }

    async fn delete_hook_reports_before(
        &mut self,
        project: ProjectId,
        day: ReportDay,
    ) -> StoreResult<u64> {
        let before = self.work.hook_reports.len();
        self.work
            .hook_reports
            .retain(|(p, kept, _, _), _| !(*p == project && *kept < day));
        Ok(u64::try_from(before - self.work.hook_reports.len()).unwrap_or(u64::MAX))
    }

    async fn pr_mergeable(&mut self, project: ProjectId, pr: &PrRef) -> StoreResult<Option<bool>> {
        Ok(self
            .work
            .pr_states
            .get(&(project, pr.clone()))
            .map(|(mergeable, _)| *mergeable))
    }

    async fn save_pr_mergeable(
        &mut self,
        project: ProjectId,
        pr: &PrRef,
        mergeable: bool,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        self.work
            .pr_states
            .insert((project, pr.clone()), (mergeable, at));
        Ok(())
    }

    async fn forget_pr_mergeable(&mut self, project: ProjectId, pr: &PrRef) -> StoreResult<()> {
        self.work.pr_states.remove(&(project, pr.clone()));
        Ok(())
    }

    async fn delete_pr_states_before(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<u64> {
        let count = self.work.pr_states.len();
        self.work
            .pr_states
            .retain(|(p, _), (_, at)| !(*p == project && *at < before));
        Ok(u64::try_from(count - self.work.pr_states.len()).unwrap_or(u64::MAX))
    }
}

#[async_trait]
impl SettingsRows for MemoryTx {
    async fn settings(&mut self, project: ProjectId) -> StoreResult<Option<SettingsDocument>> {
        Ok(self.work.settings.get(&project).cloned())
    }

    async fn put_settings(
        &mut self,
        project: ProjectId,
        document: &SettingsDocument,
    ) -> StoreResult<()> {
        self.work.settings.insert(project, document.clone());
        Ok(())
    }
}

#[async_trait]
impl UiSessionRows for MemoryTx {
    async fn insert_ui_session(
        &mut self,
        project: ProjectId,
        session: &UiSessionRecord,
    ) -> StoreResult<()> {
        if self.work.ui_sessions.contains_key(&session.hash) {
            return Err(StoreError::Duplicate);
        }
        self.work.ui_sessions.insert(
            session.hash.clone(),
            InProject {
                project,
                record: session.clone(),
            },
        );
        Ok(())
    }

    async fn ui_session(
        &mut self,
        hash: &TokenHash,
    ) -> StoreResult<Option<InProject<UiSessionRecord>>> {
        Ok(self.work.ui_sessions.get(hash).cloned())
    }

    async fn extend_ui_session(
        &mut self,
        project: ProjectId,
        hash: &TokenHash,
        expires_at: OffsetDateTime,
    ) -> StoreResult<()> {
        if let Some(session) = self.work.ui_sessions.get_mut(hash)
            && session.project == project
        {
            session.record.expires_at = expires_at;
        }
        Ok(())
    }

    async fn renew_ui_session(
        &mut self,
        project: ProjectId,
        hash: &TokenHash,
        proved_at: OffsetDateTime,
        expires_at: OffsetDateTime,
    ) -> StoreResult<()> {
        if let Some(session) = self.work.ui_sessions.get_mut(hash)
            && session.project == project
        {
            session.record.proved_at = proved_at;
            session.record.expires_at = expires_at;
        }
        Ok(())
    }

    async fn delete_ui_session(&mut self, project: ProjectId, hash: &TokenHash) -> StoreResult<()> {
        if self
            .work
            .ui_sessions
            .get(hash)
            .is_some_and(|session| session.project == project)
        {
            self.work.ui_sessions.remove(hash);
        }
        Ok(())
    }

    async fn delete_ui_sessions_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<u64> {
        let before = self.work.ui_sessions.len();
        self.work
            .ui_sessions
            .retain(|_, session| !(session.project == project && session.record.member == member));
        Ok(u64::try_from(before - self.work.ui_sessions.len()).unwrap_or(u64::MAX))
    }

    async fn delete_expired_ui_sessions(&mut self, now: OffsetDateTime) -> StoreResult<u64> {
        let before = self.work.ui_sessions.len();
        self.work
            .ui_sessions
            .retain(|_, session| session.record.expires_at >= now);
        Ok(u64::try_from(before - self.work.ui_sessions.len()).unwrap_or(u64::MAX))
    }
}
