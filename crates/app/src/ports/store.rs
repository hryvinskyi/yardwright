//! The store: one unit of work at a time over every record of every project.
//!
//! A [`Tx`] from [`Store::begin`] is a transaction that writes exclusively from its start: while one
//! is open, no other writer runs, so a use case that loads rows, decides and writes inside one `Tx` decides against
//! state nobody else changes — that is what makes every compare-and-set of the domain true. Dropping
//! a `Tx` without [`Tx::commit`] discards everything it wrote. A transaction from [`Store::read`]
//! only reads, from the state committed when it started, and runs beside the writer.
//!
//! Every method takes the project first, so tenancy is in the signature. The only exceptions find a
//! record by a key unique across projects and return the project with it ([`TokenRows::token_by_hash`],
//! [`UiSessionRows::ui_session`]), create, look up or list projects themselves ([`ProjectRows`]),
//! sweep expired browser sessions of every project ([`UiSessionRows::delete_expired_ui_sessions`]),
//! or find the projects whose slots are in use ([`SlotRows::busy_slot_projects`]), the worktree
//! pools with a hold ([`WorktreeRows::busy_worktree_pools`]), the projects whose claims wait for
//! areas ([`ClaimRows::pending_projects`]) or the projects with a confirmed channel
//! ([`NotifyRows::notify_projects`]). Three more cross projects and say so in their names: the
//! Telegram link a code was sent for ([`NotifyRows::pending_link_by_code_any_project`]), whether
//! any link waits for its code ([`NotifyRows::unexpired_link_pending_any_project`]), and the sends
//! that are due ([`NotifyRows::due_send_groups_any_project`]).
//!
//! A project that moved to another server ([`ProjectRecord::moved`]) is left out of each of these
//! that finds work to do, so nothing yw does on its own reaches it:
//! [`ProjectRows::live_project_ids`], the four listings of projects and pools, and the three named
//! for crossing projects. What finds one record by its key still finds that project's: it is read
//! here as it was. [`ProjectRows::project_ids`] names it too, for what stays here until its date.

use std::collections::BTreeSet;

use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;

use yw_domain::area::QualifiedArea;
use yw_domain::claim::{Claim, ClaimInstance};
use yw_domain::delivery::{Delivery, DeliverySubject};
use yw_domain::dependency::Dependency;
use yw_domain::event::{Event, EventKind};
use yw_domain::grant::{AskedGrant, GrantAsk, GrantBlock, GrantDecision};
use yw_domain::handle::Handle;
use yw_domain::ids::{
    EventId, GrantId, HoldId, ItemId, MemberId, MessageId, NoteId, NotificationId, ProjectId,
    SessionId, ThreadId,
};
use yw_domain::item::{ExternalRef, Hold, ItemState, ItemStatus, Link, Note, Stage};
use yw_domain::member::ExternalLogin;
use yw_domain::message::{Ack, SessionLabel};
use yw_domain::notify::{ChannelKind, NotifySubject};
use yw_domain::paths::RelPath;
use yw_domain::radar::{Footprint, FootprintDigest, FootprintEntry, Overlap, OverlapKey};
use yw_domain::repo::RepoId;
use yw_domain::report::{DayCounts, HookReport, MachineId, ReportDay};
use yw_domain::reservation::SharedPath;
use yw_domain::review::PrRef;
use yw_domain::session::SessionCheckout;
use yw_domain::settings::SettingsDocument;
use yw_domain::slot::SlotBoard;
use yw_domain::wide::WideAsk;
use yw_domain::worktree::{PoolKey, WorktreePool};

use super::forge_rows::ForgeRows;
use super::ingest_rows::TrackerIngestRows;
use super::outbox::{TrackerActionRows, TrackerStateRows};
use super::run_orders::RunOrderRows;
use super::run_rows::RunRows;
use super::search::ItemIndexRows;
use super::subtasks::SubtaskRows;
use super::tracker::TrackerTokenRows;
use crate::item_facts::ComputedLinks;
use crate::records::{
    AskedGrantRecord, BotMessage, ChannelRecord, ClaimThread, CompletionRecord, DueSend,
    EscalationRecord, GivenEvidence, GrantRecord, InProject, ItemFilter, ItemRecord, MemberRecord,
    MessageRecord, Moved, NotificationRecord, NotificationState, ProjectRecord, PrunedEvents,
    QueueFilter, QueuePosition, QueuedItem, RaisedMessage, ReadMark, RunQuestionDelivery,
    SendGroup, SendRecord, SessionRecord, SourceKey, StoredNote, ThreadActivity, ThreadRecord,
    ThreadSummary, TokenRecord, UiSessionRecord, WideAskRecord, WrittenBy,
};
use crate::token::{TokenHash, TokenPrefix};
use yw_domain::project::ProjectSlug;

/// Why the store failed. The text is for logs; people are told only that the request failed.
#[derive(Debug, Error)]
pub enum StoreError {
    /// A write broke a uniqueness rule of the store.
    #[error("a record with the same key already exists")]
    Duplicate,
    /// A stored row does not hold valid values.
    #[error("a stored record is not valid: {what}")]
    Corrupt {
        /// Which record, and what is wrong with it.
        what: String,
    },
    /// The store failed or could not be reached.
    #[error("the store failed")]
    Backend(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// The result of a store call.
pub type StoreResult<T> = Result<T, StoreError>;

/// Opens units of work.
#[async_trait]
pub trait Store: Send + Sync {
    /// Opens a transaction that writes exclusively from its start.
    ///
    /// While another transaction is open it waits for the write lock, but only for a bounded time
    /// the adapter sets; when that runs out it fails with
    /// [`StoreError::Backend`]. A use case that decides and writes opens this one, even for what it
    /// only reads.
    async fn begin(&self) -> StoreResult<Box<dyn Tx>>;

    /// Opens a transaction for reading only: it sees the records as they were committed when it
    /// started, takes no write lock, and neither waits for a writer nor holds one up. Its
    /// [`Tx::commit`] fails with [`StoreError::Backend`]; a write inside it is a mistake the store
    /// may refuse, and nothing it wrote is ever kept.
    async fn read(&self) -> StoreResult<Box<dyn Tx>>;
}

/// One unit of work over every kind of record.
#[async_trait]
pub trait Tx:
    ProjectRows
    + MemberRows
    + TokenRows
    + SessionRows
    + ItemRows
    + ItemAggregateRows
    + ItemFacts
    + ItemIndexRows
    + ClaimRows
    + RadarRows
    + DependencyRows
    + SubtaskRows
    + GrantRows
    + ThreadRows
    + ClaimThreadRows
    + AckRows
    + WideAskRows
    + AskedGrantRows
    + EscalationRows
    + SlotRows
    + WorktreeRows
    + RunRows
    + RunOrderRows
    + DeliveryRows
    + RaisedRows
    + NotifyRows
    + EventRows
    + ReportRows
    + SettingsRows
    + UiSessionRows
    + TrackerTokenRows
    + TrackerActionRows
    + TrackerStateRows
    + TrackerIngestRows
    + ForgeRows
    + Send
{
    /// Makes every write of the transaction durable and visible, all at once. A transaction whose
    /// records refer to a record of their project that does not exist commits nothing and fails
    /// with [`StoreError::Backend`].
    async fn commit(self: Box<Self>) -> StoreResult<()>;
}

/// Projects.
#[async_trait]
pub trait ProjectRows: Send {
    /// Stores a new project.
    async fn insert_project(&mut self, project: &ProjectRecord) -> StoreResult<()>;
    /// The project of this id.
    async fn project(&mut self, id: ProjectId) -> StoreResult<Option<ProjectRecord>>;
    /// The project of this slug.
    async fn project_by_slug(&mut self, slug: &ProjectSlug) -> StoreResult<Option<ProjectRecord>>;
    /// Every project, those that moved to another server included, ordered by id.
    async fn project_ids(&mut self) -> StoreResult<Vec<ProjectId>>;
    /// Every project that has not moved to another server, ordered by id.
    async fn live_project_ids(&mut self) -> StoreResult<Vec<ProjectId>>;
    /// Marks the project as moved to another server, in place of any mark before, or as served
    /// here again with `None`.
    async fn set_project_moved(
        &mut self,
        project: ProjectId,
        moved: Option<&Moved>,
    ) -> StoreResult<()>;
}

/// Members.
#[async_trait]
pub trait MemberRows: Send {
    /// Stores a new member.
    async fn insert_member(&mut self, project: ProjectId, member: &MemberRecord)
    -> StoreResult<()>;
    /// The member of this id.
    async fn member(
        &mut self,
        project: ProjectId,
        id: MemberId,
    ) -> StoreResult<Option<MemberRecord>>;
    /// The member of this handle.
    async fn member_by_handle(
        &mut self,
        project: ProjectId,
        handle: &Handle,
    ) -> StoreResult<Option<MemberRecord>>;
    /// Every member, removed ones included, ordered by handle.
    async fn members(&mut self, project: ProjectId) -> StoreResult<Vec<MemberRecord>>;
    /// Records the login the member is known by in the outside tracker, in place of any before.
    async fn set_external_login(
        &mut self,
        project: ProjectId,
        member: MemberId,
        login: &ExternalLogin,
    ) -> StoreResult<()>;
    /// Marks the member removed at `at`; a member removed before keeps their first time.
    async fn remove_member(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// When the member's last call was recorded, if one ever was.
    async fn last_call(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Option<OffsetDateTime>>;
    /// Records that the member called the service at `at`, in place of any earlier call.
    async fn record_call(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// When each member that ever had a call recorded last called, ordered by member.
    async fn last_calls(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(MemberId, OffsetDateTime)>>;
}

/// API tokens.
#[async_trait]
pub trait TokenRows: Send {
    /// Stores a new token.
    async fn insert_token(&mut self, project: ProjectId, token: &TokenRecord) -> StoreResult<()>;
    /// The token of this hash, in whichever project it is.
    async fn token_by_hash(
        &mut self,
        hash: &TokenHash,
    ) -> StoreResult<Option<InProject<TokenRecord>>>;
    /// The token of this prefix.
    async fn token_by_prefix(
        &mut self,
        project: ProjectId,
        prefix: &TokenPrefix,
    ) -> StoreResult<Option<TokenRecord>>;
    /// Every token of a member, revoked ones included, oldest first.
    async fn tokens_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<TokenRecord>>;
    /// Marks the token revoked at `at`; a token already revoked keeps its first time.
    async fn revoke_token(
        &mut self,
        project: ProjectId,
        hash: &TokenHash,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
}

/// Sessions of members.
#[async_trait]
pub trait SessionRows: Send {
    /// The session of this id.
    async fn session(
        &mut self,
        project: ProjectId,
        id: SessionId,
    ) -> StoreResult<Option<SessionRecord>>;
    /// The member's session of this label.
    async fn session_by_label(
        &mut self,
        project: ProjectId,
        member: MemberId,
        label: &SessionLabel,
    ) -> StoreResult<Option<SessionRecord>>;
    /// Stores the session, replacing the one of the same id.
    async fn save_session(
        &mut self,
        project: ProjectId,
        session: &SessionRecord,
    ) -> StoreResult<()>;
    /// Stores that a session reported working in a checkout: one record per session and checkout,
    /// whose member and time this one replaces.
    async fn save_session_checkout(
        &mut self,
        project: ProjectId,
        checkout: &SessionCheckout,
    ) -> StoreResult<()>;
    /// The checkouts the member's sessions reported at `since` or later, ordered by checkout and
    /// session.
    async fn session_checkouts(
        &mut self,
        project: ProjectId,
        member: MemberId,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<SessionCheckout>>;
    /// The members of the project with an open session registered or seen at `since` or later; a
    /// session ended since is left out.
    async fn members_seen_since(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
    ) -> StoreResult<BTreeSet<MemberId>>;
    /// Forgets every checkout the session reported.
    async fn forget_session_checkouts(
        &mut self,
        project: ProjectId,
        session: SessionId,
    ) -> StoreResult<()>;
    /// Forgets every checkout of the project last reported before `before`; answers how many.
    async fn delete_session_checkouts_before(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<u64>;
}

/// Work items.
#[async_trait]
pub trait ItemRows: Send {
    /// Stores a new item, placed after every item the project has, at the stage its status goes
    /// with.
    async fn insert_item(&mut self, project: ProjectId, item: &ItemRecord) -> StoreResult<()>;
    /// The item of this local id.
    async fn item(&mut self, project: ProjectId, id: ItemId) -> StoreResult<Option<ItemRecord>>;
    /// The item of this reference.
    async fn item_by_ref(
        &mut self,
        project: ProjectId,
        reference: &ExternalRef,
    ) -> StoreResult<Option<ItemRecord>>;
    /// The items of these ids, ordered by id; an id the project has no item of is left out.
    async fn items_of(
        &mut self,
        project: ProjectId,
        ids: &BTreeSet<ItemId>,
    ) -> StoreResult<Vec<ItemRecord>>;
    /// The items matching every filter given, ordered by id.
    async fn items(
        &mut self,
        project: ProjectId,
        filter: &ItemFilter,
    ) -> StoreResult<Vec<ItemRecord>>;
    /// Sets an item's status.
    async fn set_item_status(
        &mut self,
        project: ProjectId,
        id: ItemId,
        status: ItemStatus,
    ) -> StoreResult<()>;
    /// Replaces the facts of a stored item an importer supplies — title, hint, priority, tracker
    /// state, whether the tracker closed it, and its source — leaving its reference, status,
    /// repository and creation as they are.
    async fn update_item(&mut self, project: ProjectId, item: &ItemRecord) -> StoreResult<()>;
}

/// Work items as their aggregate holds them: the fields, rank, stage, holds and evidence of each,
/// and the notes and links written on them.
#[async_trait]
pub trait ItemAggregateRows: Send {
    /// The item of this local id, with its holds in the order they were set and the digests of
    /// the evidence given on it.
    async fn item_state(
        &mut self,
        project: ProjectId,
        id: ItemId,
    ) -> StoreResult<Option<ItemState>>;
    /// Stores what `state` holds over the stored item of its id: its fields, status, rank and
    /// stage, and its holds — a hold it no longer holds goes, a new one is added, and one whose kind
    /// changed waits for what its kind now names. Its reference, repository, creation, tracker facts
    /// and evidence are left as they are.
    async fn save_item_state(&mut self, project: ProjectId, state: &ItemState) -> StoreResult<()>;
    /// The stage of the item of this id.
    async fn item_stage(&mut self, project: ProjectId, id: ItemId) -> StoreResult<Option<Stage>>;
    /// Sets the stage of an item.
    async fn set_item_stage(
        &mut self,
        project: ProjectId,
        id: ItemId,
        stage: Stage,
    ) -> StoreResult<()>;
    /// Every item of the project in queue order (by rank, then id), with its priority and status.
    async fn queue(&mut self, project: ProjectId) -> StoreResult<Vec<QueuedItem>>;
    /// The items holding a hold that waits for `item`, ordered by id, each once.
    async fn items_waiting_for(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<ItemId>>;
    /// The items holding any hold, ordered by id, each once.
    async fn held_items(&mut self, project: ProjectId) -> StoreResult<Vec<ItemId>>;
    /// The hold stored under a source key, with its item.
    async fn hold_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<(ItemId, Hold)>>;
    /// Gives a stored hold its source key; [`StoreError::Duplicate`] when another hold of the
    /// project has it.
    async fn set_hold_source_key(
        &mut self,
        project: ProjectId,
        hold: HoldId,
        key: &SourceKey,
    ) -> StoreResult<()>;
    /// This member's active holds with a matching key prefix, newest first.
    async fn keyed_holds_by_member(
        &mut self,
        project: ProjectId,
        member: MemberId,
        prefix: &str,
    ) -> StoreResult<Vec<(ItemId, Hold, String)>>;
    /// The active holds this member made on the item without a source key.
    async fn unkeyed_holds_by_member(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<Vec<Hold>>;
    /// Stores a note, with the source key of the write that made it when it has one;
    /// [`StoreError::Duplicate`] when another note of the project has that key.
    async fn insert_note(
        &mut self,
        project: ProjectId,
        note: &Note,
        key: Option<&SourceKey>,
    ) -> StoreResult<()>;
    /// The note stored under a source key.
    async fn note_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<Note>>;
    /// Unpublished notes written by this member on this item, in the order they were written.
    async fn private_notes_by_member(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<Vec<StoredNote>>;
    /// Gives an unkeyed note its source key. The caller must select it in this transaction.
    async fn bind_note_source_key(
        &mut self,
        project: ProjectId,
        note: NoteId,
        key: &SourceKey,
    ) -> StoreResult<()>;
    /// Every note of an item, newest first.
    async fn notes_of(&mut self, project: ProjectId, item: ItemId) -> StoreResult<Vec<Note>>;
    /// Stores a link unless one of the same kind between the same two items is stored; a
    /// `differs` link is one link whichever way it was given. Answers whether it was stored.
    async fn insert_link(&mut self, project: ProjectId, link: &Link) -> StoreResult<bool>;
    /// Deletes the stored link of this kind from the one item to the other. One of another kind,
    /// and one the other way round, stay.
    async fn delete_link(&mut self, project: ProjectId, link: &Link) -> StoreResult<()>;
    /// Every link from or to an item, in the order they were stored.
    async fn links_of(&mut self, project: ProjectId, item: ItemId) -> StoreResult<Vec<Link>>;
    /// Up to `limit` events that name the item, newest first, before the event `before` when one
    /// is given. Read from the index of the items each event names, not from the whole log.
    async fn item_events(
        &mut self,
        project: ProjectId,
        item: ItemId,
        before: Option<EventId>,
        limit: usize,
    ) -> StoreResult<Vec<Event>>;
    /// Up to `limit` items matching `filter`, in queue order (by rank, then id), after the place
    /// `after` when one is given, each with its holds and the digests of its evidence.
    async fn items_in_queue(
        &mut self,
        project: ProjectId,
        filter: &QueueFilter,
        after: Option<&QueuePosition>,
        limit: usize,
    ) -> StoreResult<Vec<ItemState>>;
    /// Every hold of the project with its item: by item id, each item's holds in the order they
    /// were set.
    async fn all_holds(&mut self, project: ProjectId) -> StoreResult<Vec<(ItemId, Hold)>>;
    /// The item an import key was given to.
    async fn item_by_import_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<ItemId>>;
    /// Gives an item the key the scripted write that made it carried; [`StoreError::Duplicate`]
    /// when another item of the project has it.
    async fn set_item_import_key(
        &mut self,
        project: ProjectId,
        id: ItemId,
        key: &SourceKey,
    ) -> StoreResult<()>;
    /// Gives an item its reference in an outside tracker in place of the one it had;
    /// [`StoreError::Duplicate`] when another item of the project has it.
    async fn set_item_ref(
        &mut self,
        project: ProjectId,
        id: ItemId,
        reference: &ExternalRef,
    ) -> StoreResult<()>;
    /// Keeps evidence given on an item; [`StoreError::Duplicate`] when the item already holds
    /// evidence of that digest.
    async fn insert_evidence(
        &mut self,
        project: ProjectId,
        evidence: &GivenEvidence,
    ) -> StoreResult<()>;
    /// Records a person's attestation of evidence already held under the same text digest.
    async fn attest_evidence(
        &mut self,
        project: ProjectId,
        evidence: &GivenEvidence,
    ) -> StoreResult<()>;
    /// The evidence given on an item, in the order it was given (by time, then as it was kept).
    async fn evidence_given(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<GivenEvidence>>;
}

/// What yw computes about an item from what the store was told of it. Each store answers from
/// what it holds; nothing of it is stored on the item.
#[async_trait]
pub trait ItemFacts: Send {
    /// The item's pull requests as the events that name it report them
    /// ([`crate::item_facts::pull_requests`] over its events of the kinds
    /// [`crate::item_facts::PULL_REQUEST_EVENTS`] names, oldest first), and the footprints of its
    /// claim's branches, ordered by repository.
    async fn computed_links(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<ComputedLinks>;
}

/// The project's work graph: which item is blocked by which.
#[async_trait]
pub trait DependencyRows: Send {
    /// Every edge, ordered by item and then by blocker.
    async fn dependencies(&mut self, project: ProjectId) -> StoreResult<Vec<Dependency>>;
    /// Stores an edge, replacing the one of the same pair (and so its source).
    async fn save_dependency(&mut self, project: ProjectId, edge: &Dependency) -> StoreResult<()>;
    /// Removes the edge of this pair, if there is one.
    async fn delete_dependency(
        &mut self,
        project: ProjectId,
        item: ItemId,
        blocked_by: ItemId,
    ) -> StoreResult<()>;
}

/// Claims and the paths recorded as shared under them.
#[async_trait]
pub trait ClaimRows: Send {
    /// The item's claim, live or stale.
    async fn claim(&mut self, project: ProjectId, item: ItemId) -> StoreResult<Option<Claim>>;
    /// Every claim, live and stale, ordered by item.
    async fn claims(&mut self, project: ProjectId) -> StoreResult<Vec<Claim>>;
    /// Stores the claim, replacing the item's previous one, with the areas it waits for. A claim
    /// waiting for an area another claim of the project waits for fails with
    /// [`StoreError::Duplicate`].
    async fn save_claim(&mut self, project: ProjectId, claim: &Claim) -> StoreResult<()>;
    /// Removes the item's claim, with the areas it waits for.
    async fn delete_claim(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()>;
    /// Every project with a claim that waits for an area, ordered by id, leaving out those that
    /// moved to another server.
    async fn pending_projects(&mut self) -> StoreResult<Vec<ProjectId>>;
    /// Every path recorded as shared, ordered by claim and path.
    async fn shared_paths(&mut self, project: ProjectId) -> StoreResult<Vec<SharedPath>>;
    /// Records a path as shared under a claim; recording it twice keeps one record.
    async fn insert_shared_path(
        &mut self,
        project: ProjectId,
        shared: &SharedPath,
    ) -> StoreResult<()>;
    /// Removes every path recorded under the item's claim.
    async fn delete_shared_paths(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()>;
}

/// What claims' branches change against their base, and the overlaps found between them.
#[async_trait]
pub trait RadarRows: Send {
    /// Every footprint, without its paths, ordered by item and repository.
    async fn footprints(&mut self, project: ProjectId) -> StoreResult<Vec<Footprint>>;
    /// The footprint of the item's claim in the repository, with its paths.
    async fn footprint(
        &mut self,
        project: ProjectId,
        item: ItemId,
        repo: &RepoId,
    ) -> StoreResult<Option<(Footprint, BTreeSet<RelPath>)>>;
    /// Stores the footprint with these paths, replacing the item's footprint of that repository
    /// and every path it had.
    async fn save_footprint(
        &mut self,
        project: ProjectId,
        footprint: &Footprint,
        paths: &BTreeSet<RelPath>,
    ) -> StoreResult<()>;
    /// Replaces what the radar reads of a stored footprint's paths, leaving the paths as they are;
    /// a footprint that does not exist is left alone.
    async fn set_footprint_digest(
        &mut self,
        project: ProjectId,
        item: ItemId,
        repo: &RepoId,
        digest: &FootprintDigest,
    ) -> StoreResult<()>;
    /// Removes the item's footprint of the repository, with its paths, if there is one.
    async fn delete_footprint(
        &mut self,
        project: ProjectId,
        item: ItemId,
        repo: &RepoId,
    ) -> StoreResult<()>;
    /// Removes every footprint of the item, with its paths.
    async fn delete_footprints(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()>;
    /// The paths of the repository's footprints, of any item, that are among `paths`, ordered by
    /// item and path. The cost follows how many are asked for, not how many are stored.
    async fn footprint_entries(
        &mut self,
        project: ProjectId,
        repo: &RepoId,
        paths: &BTreeSet<RelPath>,
    ) -> StoreResult<Vec<FootprintEntry>>;
    /// Every overlap stored, ordered by key.
    async fn overlaps(&mut self, project: ProjectId) -> StoreResult<Vec<Overlap>>;
    /// Stores the overlap with its order, replacing the one of the same key, order included.
    async fn save_overlap(&mut self, project: ProjectId, overlap: &Overlap) -> StoreResult<()>;
    /// Removes the overlap of this key, if there is one.
    async fn delete_overlap(&mut self, project: ProjectId, key: &OverlapKey) -> StoreResult<()>;
    /// Removes every overlap that names the item.
    async fn delete_overlaps_of(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()>;
}

/// Grants.
#[async_trait]
pub trait GrantRows: Send {
    /// Every grant, ordered by id.
    async fn grants(&mut self, project: ProjectId) -> StoreResult<Vec<GrantRecord>>;
    /// The grant of this id.
    async fn grant(&mut self, project: ProjectId, id: GrantId) -> StoreResult<Option<GrantRecord>>;
    /// Stores a new grant.
    async fn insert_grant(&mut self, project: ProjectId, grant: &GrantRecord) -> StoreResult<()>;
    /// Removes a grant.
    async fn delete_grant(&mut self, project: ProjectId, id: GrantId) -> StoreResult<()>;
    /// Records a revoke that sticks. A block already recorded between the same two claims, members
    /// and area is kept as it is, with its first revoke time; recording it again is not an error.
    async fn insert_grant_block(
        &mut self,
        project: ProjectId,
        block: &GrantBlock,
    ) -> StoreResult<()>;
    /// Every revoke that sticks, ordered by asker, asker's item, when the asker claimed it, holder,
    /// holder's item, when the holder claimed it, and area as `repo:area`. Whether one still stands
    /// is the caller's to judge from the claims.
    async fn grant_blocks(&mut self, project: ProjectId) -> StoreResult<Vec<GrantBlock>>;
}

/// Threads, their messages, and what each member has read.
#[async_trait]
pub trait ThreadRows: Send {
    /// Stores a new thread.
    async fn insert_thread(&mut self, project: ProjectId, thread: &ThreadRecord)
    -> StoreResult<()>;
    /// The thread of this id.
    async fn thread(
        &mut self,
        project: ProjectId,
        id: ThreadId,
    ) -> StoreResult<Option<ThreadRecord>>;
    /// Stores a new message.
    async fn insert_message(
        &mut self,
        project: ProjectId,
        message: &MessageRecord,
    ) -> StoreResult<()>;
    /// The message of this id.
    async fn message(
        &mut self,
        project: ProjectId,
        id: MessageId,
    ) -> StoreResult<Option<MessageRecord>>;
    /// The thread's messages, oldest first.
    async fn messages(
        &mut self,
        project: ProjectId,
        thread: ThreadId,
    ) -> StoreResult<Vec<MessageRecord>>;
    /// Every thread of the project — about `item` only, when given — with its counts as `reader`
    /// sees them, newest activity first. Whether the reader may read each thread is decided by the
    /// caller.
    async fn thread_summaries(
        &mut self,
        project: ProjectId,
        reader: MemberId,
        item: Option<ItemId>,
    ) -> StoreResult<Vec<ThreadSummary>>;
    /// Every thread whose newest message, or whose start when it has none, is older than
    /// `before`, ordered by id.
    async fn quiet_threads(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<Vec<ThreadActivity>>;
    /// Removes a thread with its recipients, its messages, the claim it is the conversation of
    /// ([`ClaimThreadRows`]) and the notifications of what it holds with all their sends
    /// ([`NotifyRows`]), and with each message what refers to it: read marks, acknowledgements, a
    /// wide claim's announcement, a request for a grant, the record that it counted toward its
    /// author's limit, its deliveries and its escalation. Answers how many messages went; a
    /// thread that does not exist removes nothing.
    async fn delete_thread(&mut self, project: ProjectId, thread: ThreadId) -> StoreResult<u64>;
    /// Records every message of the thread that does not speak for `reader` as read by them;
    /// answers how many were not before. A member's own messages, and what yw wrote on their
    /// behalf, are never unread, so they are never counted.
    async fn mark_read(
        &mut self,
        project: ProjectId,
        reader: MemberId,
        thread: ThreadId,
        at: OffsetDateTime,
    ) -> StoreResult<u64>;
    /// Records as read by `reader`, in one statement, every message of these threads that does not
    /// speak for them and that `written_by` covers; answers how many were not read before. Which
    /// threads the reader may read is decided by the caller; an id of no thread marks nothing.
    async fn mark_read_in(
        &mut self,
        project: ProjectId,
        reader: MemberId,
        threads: &BTreeSet<ThreadId>,
        written_by: WrittenBy,
        at: OffsetDateTime,
    ) -> StoreResult<u64>;
}

/// Which conversation yw keeps with each claim's holder about that claim. The link names the
/// claim by its item, member and start, so it outlives the claim it names (an ending or a take-over
/// removes the claim first), and it goes with its conversation ([`ThreadRows::delete_thread`]).
#[async_trait]
pub trait ClaimThreadRows: Send {
    /// The conversation of the claim, with when a moved base was last told in it, if yw started
    /// one and it still exists.
    async fn claim_thread(
        &mut self,
        project: ProjectId,
        claim: &ClaimInstance,
    ) -> StoreResult<Option<ClaimThread>>;
    /// Stores a link. A second link for the same claim, or for the same conversation, fails with
    /// [`StoreError::Duplicate`].
    async fn insert_claim_thread(
        &mut self,
        project: ProjectId,
        link: &ClaimThread,
    ) -> StoreResult<()>;
    /// Records that a moved base was told in the conversation at `at`, in place of any earlier
    /// time; a conversation no claim is linked to is left alone.
    async fn set_base_moved_told_at(
        &mut self,
        project: ProjectId,
        thread: ThreadId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
}

/// The acknowledgements recipients recorded for messages, and when each member read them.
#[async_trait]
pub trait AckRows: Send {
    /// Stores an acknowledgement. A second one by the same member for the same message fails with
    /// [`StoreError::Duplicate`].
    async fn insert_ack(&mut self, project: ProjectId, ack: &Ack) -> StoreResult<()>;
    /// The acknowledgements of a message, oldest first.
    async fn acks(&mut self, project: ProjectId, message: MessageId) -> StoreResult<Vec<Ack>>;
    /// The acknowledgements of every message of a thread, oldest first.
    async fn thread_acks(&mut self, project: ProjectId, thread: ThreadId) -> StoreResult<Vec<Ack>>;
    /// Every message that asks to be acknowledged, that does not speak for `member` and that
    /// `member` has not acknowledged, newest first. Whether the member is one of its recipients is
    /// decided by the caller.
    async fn ack_requests(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<MessageRecord>>;
    /// Who read a message and when, ordered by member.
    async fn reads_of(
        &mut self,
        project: ProjectId,
        message: MessageId,
    ) -> StoreResult<Vec<ReadMark>>;
}

/// The announcements wide claims sent to the holders of their areas.
#[async_trait]
pub trait WideAskRows: Send {
    /// Stores an announcement, which yw has not acknowledged yet: one whose `acked_by_dibs` is set
    /// fails with [`StoreError::Backend`]. A second one for the same message fails with
    /// [`StoreError::Duplicate`].
    async fn insert_wide_ask(&mut self, project: ProjectId, ask: &WideAsk) -> StoreResult<()>;
    /// The announcement the message carries, if it carries one.
    async fn wide_ask(
        &mut self,
        project: ProjectId,
        message: MessageId,
    ) -> StoreResult<Option<WideAsk>>;
    /// Every announcement that neither its holder nor yw on their behalf has acknowledged yet,
    /// ordered by message, including those yw left to their holders or settled: the holder may
    /// still acknowledge them.
    async fn open_wide_asks(&mut self, project: ProjectId) -> StoreResult<Vec<WideAsk>>;
    /// The announcements of [`WideAskRows::open_wide_asks`] that still wait for yw or their
    /// holder — not settled — ordered by message. One yw left to its holder is listed, since it
    /// waits for them; one yw settled is not, although its holder may still acknowledge it.
    async fn waiting_wide_asks(&mut self, project: ProjectId) -> StoreResult<Vec<WideAsk>>;
    /// The announcements of [`WideAskRows::open_wide_asks`] not settled yet, ordered by message,
    /// each with whether yw left it to its holder and when it was sent: the `created_at` of the
    /// message that carries it. yw judges on their holders' behalf those not left to them; one
    /// left to its holder is only settled once it closes.
    async fn open_wide_asks_with_time(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(WideAskRecord, OffsetDateTime)>>;
    /// Leaves the announcement the message carries to its holder for good: yw never acknowledges
    /// it on their behalf ([`WideAskRows::open_wide_asks_with_time`] marks it), and it stays open
    /// for the holder to acknowledge. Leaving one again changes nothing, and a message that carries
    /// none is left alone.
    async fn leave_wide_ask_to_holder(
        &mut self,
        project: ProjectId,
        message: MessageId,
    ) -> StoreResult<()>;
    /// Settles the announcement the message carries at `at`, because it closed: yw stops judging
    /// it ([`WideAskRows::open_wide_asks_with_time`] leaves it out) and never acknowledges it, and
    /// it stays open for the holder to acknowledge. One settled already keeps its first time, one
    /// yw acknowledged is not settled, and a message that carries none is left alone.
    async fn settle_wide_ask(
        &mut self,
        project: ProjectId,
        message: MessageId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Records that yw acknowledged the announcement the message carries on its holder's behalf,
    /// at `at`, because of `because`. An announcement yw already acknowledged keeps its first
    /// acknowledgement, a settled one is not acknowledged, and a message that carries none is left
    /// alone. `because` is never
    /// [`GrantDecision::Holder`], which the store refuses as [`StoreError::Backend`].
    async fn mark_wide_ask_acked_by_dibs(
        &mut self,
        project: ProjectId,
        message: MessageId,
        at: OffsetDateTime,
        because: GrantDecision,
    ) -> StoreResult<()>;
}

/// The grants members asked of the holders of areas.
#[async_trait]
pub trait AskedGrantRows: Send {
    /// Stores a request. A second one for the same message fails with [`StoreError::Duplicate`].
    async fn insert_asked_grant(
        &mut self,
        project: ProjectId,
        asked: &AskedGrant,
    ) -> StoreResult<()>;
    /// Every unsettled request put to `holder` that they have not answered — they wrote no message
    /// in the conversation it started — ordered by message, each with whether yw left it to them;
    /// one left to them is listed as any other, since they still decide it. Whether one still
    /// waits for their decision is decided by the caller.
    async fn unanswered_asked_grants(
        &mut self,
        project: ProjectId,
        holder: MemberId,
    ) -> StoreResult<Vec<AskedGrantRecord>>;
    /// Every request of the project not settled yet, whether or not its holder answered, each with
    /// whether yw left it to its holder and when it was asked: the `created_at` of the message
    /// that asked. Ordered by message. yw decides on their holders' behalf those not left to
    /// them; one left to its holder is only settled once it closes.
    async fn unsettled_asked_grants(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(AskedGrantRecord, OffsetDateTime)>>;
    /// Leaves the request the message asked to its holder for good: yw never grants it on their
    /// behalf ([`AskedGrantRows::unsettled_asked_grants`] marks it), and it is still listed for the
    /// holder ([`AskedGrantRows::unanswered_asked_grants`]) until settled. Leaving one again changes
    /// nothing, and a message that asked none is left alone.
    async fn leave_asked_grant_to_holder(
        &mut self,
        project: ProjectId,
        message: MessageId,
    ) -> StoreResult<()>;
    /// Settles the request the message asked, at `at`, so that yw never decides it again. A
    /// request settled already keeps its first time, and a message that asked none is left alone.
    async fn settle_asked_grant(
        &mut self,
        project: ProjectId,
        message: MessageId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Settles, at `at`, every unsettled request `asker` put to `holder` in `area` for `item`,
    /// leaving their requests for other items as they are.
    async fn settle_asked_grants_for_item(
        &mut self,
        project: ProjectId,
        asked: &GrantAsk,
        holder: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Settles, at `at`, every unsettled request `asker` put to `holder` in `area`, whatever the
    /// item it was asked for.
    async fn settle_asked_grants_between(
        &mut self,
        project: ProjectId,
        asker: MemberId,
        holder: MemberId,
        area: &QualifiedArea,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
}

/// The escalations members sent to the arbiters.
#[async_trait]
pub trait EscalationRows: Send {
    /// Stores an escalation. A second one for the same message fails with
    /// [`StoreError::Duplicate`].
    async fn insert_escalation(
        &mut self,
        project: ProjectId,
        escalation: &EscalationRecord,
    ) -> StoreResult<()>;
    /// The escalations that still wait — none of the arbiters stored with each has acknowledged its
    /// message — newest first. A settled one is never read, so the cost follows what is open, not
    /// the history.
    async fn open_escalations(&mut self, project: ProjectId) -> StoreResult<Vec<EscalationRecord>>;
    /// Records that the pair of tied claims `tie`, by its two work items, the lower first, was put
    /// to the arbiters of the escalation whose message is `message`. A pair it already carries is
    /// kept once, and a message that stores no escalation changes nothing.
    async fn add_escalation_tie(
        &mut self,
        project: ProjectId,
        message: MessageId,
        tie: [ItemId; 2],
    ) -> StoreResult<()>;
}

/// What reached a member while they worked, one delivery per member and subject.
#[async_trait]
pub trait DeliveryRows: Send {
    /// Stores a delivery. A second one of the same subject to the same member fails with
    /// [`StoreError::Duplicate`], whichever session claims it.
    async fn insert_delivery(&mut self, project: ProjectId, delivery: &Delivery)
    -> StoreResult<()>;
    /// The member's delivery of the subject, if one was claimed.
    async fn delivery(
        &mut self,
        project: ProjectId,
        member: MemberId,
        subject: &DeliverySubject,
    ) -> StoreResult<Option<Delivery>>;
    /// The member's deliveries of any of these subjects, in the order of `subjects`.
    async fn deliveries(
        &mut self,
        project: ProjectId,
        member: MemberId,
        subjects: &[DeliverySubject],
    ) -> StoreResult<Vec<Delivery>>;
}

/// The high and urgent messages members wrote themselves, which the project limits per hour.
#[async_trait]
pub trait RaisedRows: Send {
    /// Records that `member` wrote `message`, counted toward their limit, at `at`. A message is
    /// recorded once; a second record of it fails with [`StoreError::Duplicate`].
    async fn insert_raised(
        &mut self,
        project: ProjectId,
        member: MemberId,
        message: MessageId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// When the member's counted messages written at or after `since` were written, oldest
    /// first.
    async fn raised_since(
        &mut self,
        project: ProjectId,
        member: MemberId,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<OffsetDateTime>>;
}

/// What yw tells members outside their sessions: their channels, the notifications it made for
/// them, and the sends of each notification on each channel, with the reads that decide what is
/// told and what is sent.
///
/// A notification is unique per member and subject, and a send per notification and kind, so
/// recording either twice changes nothing. A notification that leaves
/// [`NotificationState::Pending`] takes its pending sends with it. A member's channels, the
/// notifications and their sends go with their member's removal through the use case, and with
/// their conversation through [`ThreadRows::delete_thread`].
#[async_trait]
pub trait NotifyRows: Send {
    /// The project's messages of high or urgent importance written at or after `from` and before
    /// `to`, oldest first (by time, then by id), each with its conversation, whether a request
    /// for a grant was made by it (settled or not), and the arbiters of the escalation whose
    /// message it is (settled or open). Whom each one reaches is the caller's to decide. The cost
    /// follows how many raised messages the window holds, not how many messages there are.
    async fn raised_messages(
        &mut self,
        project: ProjectId,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> StoreResult<Vec<RaisedMessage>>;

    /// Every project in which a member has a confirmed channel, ordered by id, leaving out those
    /// that moved to another server.
    async fn notify_projects(&mut self) -> StoreResult<Vec<ProjectId>>;

    /// Stores the member's channel of its kind, replacing the one they had. A pending channel
    /// whose code hash another pending channel of any project has fails with
    /// [`StoreError::Duplicate`].
    async fn put_channel(&mut self, project: ProjectId, channel: &ChannelRecord)
    -> StoreResult<()>;

    /// The member's channels, in whatever state, ordered by the kind's key.
    async fn channels_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<ChannelRecord>>;

    /// Removes the member's channel of this kind; answers whether there was one.
    async fn delete_channel(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<bool>;

    /// Removes every channel of the member, and when yw last drew a code for each kind of theirs;
    /// answers how many channels.
    async fn delete_channels_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<u64>;

    /// When yw last drew a code for the member's channel of this kind, if it ever did. The
    /// moment is kept apart from the channel: nothing done to the channel, its removal included,
    /// changes it; only [`NotifyRows::delete_channels_of`] and [`NotifyRows::forget_code_drawn`]
    /// remove it.
    async fn code_drawn_at(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<Option<OffsetDateTime>>;

    /// Records that yw drew a code for the member's channel of this kind at `at`, in place of
    /// the moment before.
    async fn record_code_drawn(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        at: OffsetDateTime,
    ) -> StoreResult<()>;

    /// Removes when yw last drew a code for the member's channel of this kind; answers whether
    /// that was recorded.
    async fn forget_code_drawn(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<bool>;

    /// Every member of the project with a confirmed channel, with when the earliest of their
    /// confirmed channels was confirmed, ordered by member. A pending or a broken channel does
    /// not count.
    async fn members_confirmed_since(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(MemberId, OffsetDateTime)>>;

    /// The pending Telegram link whose code has this hash, in whichever project it is, expired or
    /// not: whether its code is still valid is the caller's to decide. A pending channel of
    /// another kind is never found here, nor is a link of a project that moved to another server.
    async fn pending_link_by_code_any_project(
        &mut self,
        code: &TokenHash,
    ) -> StoreResult<Option<InProject<ChannelRecord>>>;

    /// Whether a pending Telegram link of any project has a code still valid at `now`: one that
    /// expires after it. The links of a project that moved to another server do not count.
    async fn unexpired_link_pending_any_project(
        &mut self,
        now: OffsetDateTime,
    ) -> StoreResult<bool>;

    /// Removes the project's pending channels, of every kind, whose code is no longer valid at
    /// `now`: it expired at or before it. Answers how many went.
    async fn delete_expired_pending_channels(
        &mut self,
        project: ProjectId,
        now: OffsetDateTime,
    ) -> StoreResult<u64>;

    /// The project's enabled run question channels, by member and kind's key.
    async fn run_question_opt_ins(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(MemberId, ChannelKind)>>;

    /// Changes a member's opt-in for a confirmed email or Telegram channel. Turning it off
    /// removes unfinished deliveries and reply links. Answers whether the setting changed.
    async fn set_run_question_opt_in(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        enabled: bool,
    ) -> StoreResult<bool>;

    /// Delivery progress for this member and active question hold on this channel.
    async fn run_question_delivery(
        &mut self,
        project: ProjectId,
        member: MemberId,
        hold: HoldId,
        kind: ChannelKind,
    ) -> StoreResult<Option<RunQuestionDelivery>>;

    /// Saves an attempt for an opted-in confirmed link and an active hold set by its member.
    /// The confirmation stamp must still match. A sent row and a newer attempt remain unchanged.
    /// An exact replay changes nothing. Answers whether the stored record changed.
    async fn put_run_question_delivery(
        &mut self,
        project: ProjectId,
        record: &RunQuestionDelivery,
    ) -> StoreResult<bool>;

    /// The active question a Telegram reply can address on this member's confirmed link.
    async fn run_question_telegram_reply(
        &mut self,
        project: ProjectId,
        member: MemberId,
        confirmed_at: OffsetDateTime,
        message: BotMessage,
    ) -> StoreResult<Option<RunQuestionDelivery>>;

    /// Whether any project's active question has a Telegram message awaiting replies. A
    /// project that moved to another server does not count.
    async fn run_question_telegram_pending_any_project(&mut self) -> StoreResult<bool>;

    /// Stores a notification; answers whether it is new. When the member already has one of the
    /// same subject, whatever its state, nothing changes and the answer is `false`. One whose id
    /// another notification of the project has fails with [`StoreError::Duplicate`].
    async fn insert_notification(
        &mut self,
        project: ProjectId,
        notification: &NotificationRecord,
    ) -> StoreResult<bool>;

    /// The notification of this id.
    async fn notification(
        &mut self,
        project: ProjectId,
        id: NotificationId,
    ) -> StoreResult<Option<NotificationRecord>>;

    /// Whether the member has a notification of this subject, whatever its state.
    async fn has_notification(
        &mut self,
        project: ProjectId,
        member: MemberId,
        subject: NotifySubject,
    ) -> StoreResult<bool>;

    /// The project's pending notifications, oldest first (by creation, then by id).
    async fn pending_notifications(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<NotificationRecord>>;

    /// Replaces the notification's state; answers whether it exists. A state other than
    /// [`NotificationState::Pending`] removes, in the same call, every send of it still pending,
    /// and keeps the sent and failed ones.
    async fn set_notification_state(
        &mut self,
        project: ProjectId,
        id: NotificationId,
        state: NotificationState,
    ) -> StoreResult<bool>;

    /// Removes the project's notifications withdrawn or done before `before`, with all their
    /// sends; a pending one is never removed here. Answers how many notifications went.
    async fn delete_settled_notifications_before(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<u64>;

    /// Stores a send; answers whether it is new. When the notification already has a send of the
    /// same kind, nothing changes and the answer is `false`.
    async fn insert_send(&mut self, project: ProjectId, send: &SendRecord) -> StoreResult<bool>;

    /// The sends of a notification, in whatever state, ordered by the kind's key.
    async fn sends_of(
        &mut self,
        project: ProjectId,
        notification: NotificationId,
    ) -> StoreResult<Vec<SendRecord>>;

    /// Up to `limit` groups, of every project, each with a pending send of a pending notification
    /// due at `now` (its next attempt at or before it): oldest due first, by the earliest next
    /// attempt among the group's due sends, then by project, member and the kind's key. The bound
    /// counts groups, so a group is never cut in two ([`NotifyRows::due_sends_of`] reads it whole).
    /// A project that moved to another server has no group here and takes none of the bound.
    async fn due_send_groups_any_project(
        &mut self,
        now: OffsetDateTime,
        limit: usize,
    ) -> StoreResult<Vec<SendGroup>>;

    /// Every pending send of a pending notification of the member, on this kind of channel, due
    /// at `now`, each with its notification and that notification's conversation; oldest due
    /// first (by next attempt, then by notification).
    async fn due_sends_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        now: OffsetDateTime,
    ) -> StoreResult<Vec<DueSend>>;

    /// Replaces the state, the attempts and the next attempt of the send of this notification and
    /// kind; answers whether it exists. A send that no longer exists is not stored again.
    async fn update_send(&mut self, project: ProjectId, send: &SendRecord) -> StoreResult<bool>;

    /// Removes the send of this notification and kind, if there is one.
    async fn delete_send(
        &mut self,
        project: ProjectId,
        notification: NotificationId,
        kind: ChannelKind,
    ) -> StoreResult<()>;

    /// When each message sent to the member's channel of this kind at or after `since` was sent:
    /// one time per batch, oldest first.
    async fn sent_batches_since(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<OffsetDateTime>>;

    /// Removes every pending send to the member's channel of this kind, keeping the sent and
    /// failed ones; answers how many went.
    async fn delete_pending_sends_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
        kind: ChannelKind,
    ) -> StoreResult<u64>;
}

/// The holds, waiters and offers of the project's slots.
#[async_trait]
pub trait SlotRows: Send {
    /// Every hold, waiter and offer, holds and offers ordered by slot, waiters by place.
    async fn slot_board(&mut self, project: ProjectId) -> StoreResult<SlotBoard>;
    /// Replaces every hold, waiter and offer of the project with these.
    async fn put_slot_board(&mut self, project: ProjectId, board: &SlotBoard) -> StoreResult<()>;
    /// Every project with a hold, a waiter or an offer, ordered by id, leaving out those that
    /// moved to another server.
    async fn busy_slot_projects(&mut self) -> StoreResult<Vec<ProjectId>>;
}

/// The holds of the worktree pools of the project's members. A pool exists only through its holds:
/// one where nothing is held is not stored.
#[async_trait]
pub trait WorktreeRows: Send {
    /// The holds of one pool, ordered by worktree; an empty pool of that key when nothing is held.
    async fn worktree_pool(
        &mut self,
        project: ProjectId,
        key: &PoolKey,
    ) -> StoreResult<WorktreePool>;
    /// Every pool of the project with a hold, ordered by key, each with its holds ordered by
    /// worktree.
    async fn worktree_pools(&mut self, project: ProjectId) -> StoreResult<Vec<WorktreePool>>;
    /// Replaces every hold of the pool of `pool.key()` with the holds of `pool`; an empty pool
    /// removes them all.
    async fn put_worktree_pool(
        &mut self,
        project: ProjectId,
        pool: &WorktreePool,
    ) -> StoreResult<()>;
    /// Every pool with a hold, of every project that has not moved to another server, ordered by
    /// project and key.
    async fn busy_worktree_pools(&mut self) -> StoreResult<Vec<(ProjectId, PoolKey)>>;
}

/// The project's append-only event log.
#[async_trait]
pub trait EventRows: Send {
    /// Appends an event; its id is larger than every id the project's log had.
    async fn append_event(
        &mut self,
        project: ProjectId,
        at: OffsetDateTime,
        kind: &EventKind,
    ) -> StoreResult<EventId>;
    /// Up to `limit` events after `after` (from the first when `None`), oldest first.
    async fn events_after(
        &mut self,
        project: ProjectId,
        after: Option<EventId>,
        limit: usize,
    ) -> StoreResult<Vec<Event>>;
    /// The id of the newest event.
    async fn latest_event(&mut self, project: ProjectId) -> StoreResult<Option<EventId>>;
    /// Removes the project's events appended before `before` that the retention does not keep
    /// ([`EventKind::kept`]) and remembers the newest id among those removed as the point a
    /// reader's cursor must not be behind; answers how many went.
    async fn delete_events_before(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<PrunedEvents>;
    /// The newest id removed from the project's log, `None` while nothing was ever removed.
    async fn events_pruned_through(&mut self, project: ProjectId) -> StoreResult<Option<EventId>>;
    /// Up to `limit` completions the log records at or after `since`, newest first (by time, then
    /// by position in the log).
    async fn completions_since(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
        limit: usize,
    ) -> StoreResult<Vec<CompletionRecord>>;
    /// Up to `limit` events of the kinds named (by [`EventKind::name`]) appended at or after
    /// `from` and before `to`, after the event `after` when one is given, in log order: read page
    /// by page, the last event of a page being the next page's `after`. The cost follows how many
    /// such events there are, not the length of the log.
    async fn events_of_kinds(
        &mut self,
        project: ProjectId,
        names: &[&str],
        window: (OffsetDateTime, OffsetDateTime),
        after: Option<EventId>,
        limit: usize,
    ) -> StoreResult<Vec<Event>>;
}

/// What members' machines reported, one report per member, machine and day, and whether each pull
/// request an integration reported merges cleanly.
#[async_trait]
pub trait ReportRows: Send {
    /// The counts kept for the member's machine on the day.
    async fn hook_report(
        &mut self,
        project: ProjectId,
        member: MemberId,
        machine: &MachineId,
        day: ReportDay,
    ) -> StoreResult<Option<DayCounts>>;
    /// Stores the report, replacing the one of the same member, machine and day, the machine's
    /// name included.
    async fn save_hook_report(
        &mut self,
        project: ProjectId,
        report: &HookReport,
    ) -> StoreResult<()>;
    /// The reports of the days from `from` to `to`, both included, ordered by day, member and
    /// machine id.
    async fn hook_reports(
        &mut self,
        project: ProjectId,
        from: ReportDay,
        to: ReportDay,
    ) -> StoreResult<Vec<HookReport>>;
    /// Removes the reports of the days before `day`; answers how many went.
    async fn delete_hook_reports_before(
        &mut self,
        project: ProjectId,
        day: ReportDay,
    ) -> StoreResult<u64>;
    /// Whether the pull request merged cleanly when it was last reported, if it ever was.
    async fn pr_mergeable(&mut self, project: ProjectId, pr: &PrRef) -> StoreResult<Option<bool>>;
    /// Records whether the pull request merges cleanly, as reported at `at`, in place of what was
    /// reported before.
    async fn save_pr_mergeable(
        &mut self,
        project: ProjectId,
        pr: &PrRef,
        mergeable: bool,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Forgets what was reported about the pull request, as if it never was.
    async fn forget_pr_mergeable(&mut self, project: ProjectId, pr: &PrRef) -> StoreResult<()>;
    /// Removes what was last reported before `before` about pull requests; answers how many went.
    async fn delete_pr_states_before(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<u64>;
}

/// The project's settings document.
#[async_trait]
pub trait SettingsRows: Send {
    /// The stored settings, `None` when the project never had any.
    async fn settings(&mut self, project: ProjectId) -> StoreResult<Option<SettingsDocument>>;
    /// Stores the settings, replacing the previous ones.
    async fn put_settings(
        &mut self,
        project: ProjectId,
        document: &SettingsDocument,
    ) -> StoreResult<()>;
}

/// Browser sessions.
#[async_trait]
pub trait UiSessionRows: Send {
    /// Stores a new browser session.
    async fn insert_ui_session(
        &mut self,
        project: ProjectId,
        session: &UiSessionRecord,
    ) -> StoreResult<()>;
    /// The browser session of this hash, in whichever project it is.
    async fn ui_session(
        &mut self,
        hash: &TokenHash,
    ) -> StoreResult<Option<InProject<UiSessionRecord>>>;
    /// Moves a browser session's end.
    async fn extend_ui_session(
        &mut self,
        project: ProjectId,
        hash: &TokenHash,
        expires_at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Removes a browser session.
    async fn delete_ui_session(&mut self, project: ProjectId, hash: &TokenHash) -> StoreResult<()>;
    /// Removes every browser session of a member; answers how many.
    async fn delete_ui_sessions_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<u64>;
    /// Removes the browser sessions of every project that ended before `now`; answers how many.
    async fn delete_expired_ui_sessions(&mut self, now: OffsetDateTime) -> StoreResult<u64>;
}
