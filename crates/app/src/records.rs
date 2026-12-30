//! The records the store keeps and the use cases read and write. Each holds validated values only, so
//! a record read back from the store is as valid as the one written.

use std::collections::BTreeSet;

use time::OffsetDateTime;

use yw_domain::area::QualifiedArea;
use yw_domain::claim::ClaimInstance;
use yw_domain::escalation::EscalationSubject;
use yw_domain::event::Event;
use yw_domain::grant::{AskedGrant, Grant, GrantDecision};
use yw_domain::handle::Handle;
use yw_domain::ids::{
    BatchId, EventId, GrantId, HoldId, ItemId, MemberId, MessageId, NoteId, NotificationId,
    ProjectId, SessionId, ThreadId,
};
use yw_domain::import::KnownItem;
use yw_domain::item::{
    ClaimOpening, Evidence, EvidenceDigest, ExternalRef, Hold, ItemMeta, ItemRepository, ItemShut,
    ItemStatus, ModuleName, Note, NoteOrigin, Priority, QaOutcome, Rank, Reaction, Severity,
    SourceId, SourceStatus, Stage, Title, claim_opening,
};
use yw_domain::label::{Label, LabelFilter};
use yw_domain::member::Role;
use yw_domain::message::{Author, Body, Importance, Recipients, SessionLabel, Subject};
use yw_domain::notify::{ChannelAddress, ChannelKind, NotifySubject};
use yw_domain::ready::Candidate;
use yw_domain::session::HostName;
use yw_domain::settings::TrackerSettings;
use yw_domain::wide::WideAsk;

use crate::public_url::PublicUrl;
use crate::run_note_text;
use crate::token::{TokenHash, TokenPrefix};
use yw_domain::member::DisplayName;
use yw_domain::member::ExternalLogin;
use yw_domain::project::{Ends, ProjectLook, ProjectSlug};
use yw_domain::session::AgentLabel;

pub use crate::source_key::{SourceKey, SourceKeyError};

/// A stored note and the key of the write it belongs to, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredNote {
    /// What was written.
    pub note: Note,
    /// The note's idempotence key.
    pub source_key: Option<SourceKey>,
}

impl StoredNote {
    /// How the note got into the project, as its key tells. A note without one was
    /// written by hand, unless its words are those of a run's question or answer, which an older
    /// client recorded.
    pub fn origin(&self) -> NoteOrigin {
        match &self.source_key {
            Some(key) => key.origin(),
            None if run_note_text::is_of_a_run(self.note.text.as_str()) => NoteOrigin::ByKey,
            None => NoteOrigin::ByHand,
        }
    }
}

/// Why a member begins to follow an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowedBy {
    /// They asked to.
    Hand,
    /// They made it, took it or wrote on it. This never brings back a follow they ended.
    Deed,
}

/// Which news of a member is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhichNews {
    /// All of it.
    All,
    /// What they have not read.
    Unread,
    /// What these events are, read or not. One that is no news of theirs is left out.
    These(BTreeSet<EventId>),
}

/// An event of an item that a member follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredNews {
    /// The event.
    pub event: Event,
    /// The item they follow; of two that the event names, the one it is about first.
    pub item: ItemId,
    /// Whether they read it.
    pub read: bool,
}

/// A reaction a member gave to a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GivenReaction {
    /// The note.
    pub note: NoteId,
    /// Who gave it.
    pub by: MemberId,
    /// The reaction.
    pub reaction: Reaction,
    /// When.
    pub at: OffsetDateTime,
}

/// A place in a project's queue: items are read by rank, then by id, so an item sharing a rank
/// with another still has a place of its own.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QueuePosition {
    /// The rank.
    pub rank: Rank,
    /// The item.
    pub id: ItemId,
}

/// Which items to read in queue order. Every filter given must match; an empty set of stages
/// matches every stage.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueueFilter {
    /// Only items at one of these stages.
    pub stages: BTreeSet<Stage>,
    /// Only items of this module.
    pub module: Option<ModuleName>,
    /// Only items of this severity.
    pub severity: Option<Severity>,
    /// Only items this member holds a claim on, live or stale.
    pub holder: Option<MemberId>,
    /// Only items that hold a hold (`true`) or hold none (`false`).
    pub held: Option<bool>,
    /// Only items whose reference names an issue yw writes to, or only the others.
    pub published: Option<PublishedFilter>,
    /// Only items that are part of this one.
    pub parent: Option<ItemId>,
    /// Only items told apart by their labels.
    pub labels: Option<LabelFilter>,
}

/// A label of a project, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptLabel {
    /// The label.
    pub label: Label,
    /// How many items have it, whatever stage they are at.
    pub items: u64,
}

/// Items told apart by whether their reference names an issue of a repository the project
/// tracks: one that starts with one of `prefixes`, compared as written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublishedFilter {
    /// Only items whose reference starts with one of the prefixes (`true`), or only the others,
    /// items with no reference among them (`false`).
    pub published: bool,
    /// The text every reference to an issue of a tracked repository starts with
    /// (`gh:acme/widgets#`).
    pub prefixes: BTreeSet<String>,
}

/// What the last check of an item came to, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptQa {
    /// The outcome.
    pub outcome: QaOutcome,
    /// The hold it put on the item for a person, while it stands.
    pub waits: Option<Hold>,
}

/// Evidence given on an item, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GivenEvidence {
    /// The item.
    pub item: ItemId,
    /// Who gave it.
    pub by: MemberId,
    /// When.
    pub at: OffsetDateTime,
    /// What it says.
    pub text: Evidence,
    /// The digest it is known by: the same text given again is the same evidence.
    pub digest: EvidenceDigest,
}

/// An item's place in its project's queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedItem {
    /// The item.
    pub id: ItemId,
    /// Its place.
    pub rank: Rank,
    /// How soon it should be done.
    pub priority: Priority,
    /// Its claim state.
    pub status: ItemStatus,
}

/// A record found without knowing its project beforehand, together with the project it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InProject<T> {
    /// The project the record belongs to.
    pub project: ProjectId,
    /// The record.
    pub record: T,
}

/// A project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRecord {
    /// Its id.
    pub id: ProjectId,
    /// The slug people address it by; unique among projects.
    pub slug: ProjectSlug,
    /// How it looks to a reader.
    pub look: ProjectLook,
    /// When it was created.
    pub created_at: OffsetDateTime,
    /// That it moved to another server; `None` while it is served here.
    pub moved: Option<Moved>,
    /// That it is to be deleted; `None` while nobody asked for it.
    pub ends: Option<Ends>,
}

impl ProjectRecord {
    /// A project served here, which nobody gave a look of its own.
    pub fn new(id: ProjectId, slug: ProjectSlug, created_at: OffsetDateTime) -> Self {
        Self {
            id,
            slug,
            look: ProjectLook::default(),
            created_at,
            moved: None,
            ends: None,
        }
    }

    /// Why the project takes no changes; `None` while it takes them. That it moved is told first: a
    /// reader finds the project that goes on there.
    pub fn closed(&self) -> Option<Closed<'_>> {
        let moved = self.moved.as_ref().map(Closed::Moved);
        moved.or_else(|| self.ends.as_ref().map(Closed::Ends))
    }
}

/// Why a project takes no changes. It is still read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed<'a> {
    /// It moved to another server.
    Moved(&'a Moved),
    /// It is to be deleted.
    Ends(&'a Ends),
}

/// Why a project takes no changes, as its members are told it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToldClosed {
    /// It moved to another server.
    Moved(Moved),
    /// It is to be deleted.
    Ends {
        /// When its time runs out.
        at: OffsetDateTime,
        /// The admin who asked for it; `None` for the service's operator.
        by: Option<Handle>,
    },
}

/// That a project moved to another server: what is kept here is the state it left with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// When it was last exported. Each export of a project is marked later than the one before it,
    /// so the time tells whose mark this is.
    pub at: OffsetDateTime,
    /// The address of the server it moved to, when the operator gave it.
    pub to: Option<PublicUrl>,
}

/// A member of a project: a person, or an integration bot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberRecord {
    /// Its id.
    pub id: MemberId,
    /// The handle, unique within the project.
    pub handle: Handle,
    /// The name it is shown by.
    pub display_name: DisplayName,
    /// Its login in an outside system, when it has one.
    pub external_login: Option<ExternalLogin>,
    /// What it may do.
    pub role: Role,
    /// When it joined.
    pub created_at: OffsetDateTime,
    /// When it was removed from the project, if it was. A removed member is kept, so the records
    /// that name them still read, but takes part in nothing any more.
    pub removed_at: Option<OffsetDateTime>,
}

impl MemberRecord {
    /// Whether the member is still in the project.
    pub fn is_present(&self) -> bool {
        self.removed_at.is_none()
    }
}

/// An API token of a member, kept as its hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenRecord {
    /// The hash of the token; unique among all tokens.
    pub hash: TokenHash,
    /// The token's prefix; unique within the project.
    pub prefix: TokenPrefix,
    /// The member it authenticates.
    pub member: MemberId,
    /// When it was issued.
    pub created_at: OffsetDateTime,
    /// When it was revoked, if it was.
    pub revoked_at: Option<OffsetDateTime>,
    /// The hash of the key it was asked for with, when the request had one: the same request sent
    /// again is known by it.
    pub again_key: Option<TokenHash>,
}

impl TokenRecord {
    /// Whether the token still authenticates.
    pub fn is_active(&self) -> bool {
        self.revoked_at.is_none()
    }
}

/// One running agent process, MCP server or browser of a member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRecord {
    /// Its id.
    pub id: SessionId,
    /// Its member.
    pub member: MemberId,
    /// The machine it runs on.
    pub host: HostName,
    /// Its label; unique per member.
    pub label: SessionLabel,
    /// The kind of agent it runs, as reported.
    pub agent: AgentLabel,
    /// Whether it can be woken while idle.
    pub push: bool,
    /// When it last registered or sent a heartbeat.
    pub last_seen: OffsetDateTime,
    /// When it was ended; `None` while it is open. An ended session stays registered, so that its
    /// label keeps its id, and does not count as at work.
    pub ended_at: Option<OffsetDateTime>,
}

impl SessionRecord {
    /// Whether the session is open: never ended, or registered or seen since it last was.
    pub fn is_open(&self) -> bool {
        self.ended_at.is_none()
    }

    /// The session registered again or sent a heartbeat at `at`: it is seen then, and open again
    /// if it was ended.
    pub fn seen(&mut self, at: OffsetDateTime) {
        self.last_seen = at;
        self.ended_at = None;
    }

    /// The session ended at `at`.
    pub fn end(&mut self, at: OffsetDateTime) {
        self.ended_at = Some(at);
    }
}

/// A work item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemRecord {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker; unique within the project.
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// Where it stands.
    pub status: ItemStatus,
    /// The repository it belongs to, as its reference said when it was created.
    pub repository: ItemRepository,
    /// The areas the work will probably touch.
    pub areas_hint: BTreeSet<QualifiedArea>,
    /// How soon it should be done.
    pub priority: Priority,
    /// The outside tracker's own state of it.
    pub source_status: Option<SourceStatus>,
    /// Whether the outside tracker closed it.
    pub closed: bool,
    /// The source an importer listed it from.
    pub source: Option<SourceId>,
    /// Who created it.
    pub created_by: MemberId,
    /// The login its issue was opened under on the tracker, when it was made from an issue that
    /// someone who is no member opened: it is then created by the tracker's reader.
    pub tracker_author: Option<ExternalLogin>,
    /// When it was created.
    pub created_at: OffsetDateTime,
}

impl AsRef<Grant> for GrantRecord {
    fn as_ref(&self) -> &Grant {
        &self.grant
    }
}

impl ItemRecord {
    /// A new open item with only a title: no hint, the default priority, no tracker state, listed
    /// by no source.
    pub fn new(
        id: ItemId,
        external_ref: Option<ExternalRef>,
        title: Title,
        repository: ItemRepository,
        created_by: MemberId,
        created_at: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            external_ref,
            title,
            status: ItemStatus::Open,
            repository,
            areas_hint: BTreeSet::new(),
            priority: Priority::default(),
            source_status: None,
            closed: false,
            source: None,
            created_by,
            tracker_author: None,
            created_at,
        }
    }

    /// Whether the item is done or dropped.
    pub fn is_closed(&self) -> bool {
        matches!(self.status, ItemStatus::Done | ItemStatus::Dropped)
    }

    /// How a claim may be made on the item, given where it stands and what its tracker says. A
    /// tracker reports the item's state when an importer lists it, or when its reference names an
    /// issue of a repository `tracker` reads, whoever opened that issue.
    ///
    /// # Errors
    /// [`ItemShut`] when the item is done or dropped and no tracker has it open.
    pub fn claim_opening(
        &self,
        tracker: Option<&TrackerSettings>,
    ) -> Result<ClaimOpening, ItemShut> {
        let read = tracker.is_some_and(|tracker| {
            tracker
                .publication(self.external_ref.as_ref())
                .issue()
                .is_some()
        });
        claim_opening(self.status, self.source.is_some() || read, self.closed)
    }

    /// The facts an importer supplies about the item.
    pub fn meta(&self) -> ItemMeta {
        ItemMeta {
            title: self.title.clone(),
            areas_hint: self.areas_hint.clone(),
            priority: self.priority,
            source_status: self.source_status.clone(),
            closed: self.closed,
        }
    }

    /// Replaces the facts an importer supplies about the item.
    pub fn set_meta(&mut self, meta: ItemMeta) {
        self.title = meta.title;
        self.areas_hint = meta.areas_hint;
        self.priority = meta.priority;
        self.source_status = meta.source_status;
        self.closed = meta.closed;
    }

    /// The item as an import compares it.
    pub fn known(&self) -> KnownItem {
        KnownItem {
            id: self.id,
            reference: self.external_ref.clone(),
            status: self.status,
            repository: self.repository.clone(),
            meta: self.meta(),
            source: self.source.clone(),
        }
    }

    /// The item as the ready list weighs it, at its place in the queue and with its holds.
    pub fn candidate<'a>(&'a self, rank: &'a Rank, holds: &'a [Hold]) -> Candidate<'a> {
        Candidate {
            id: self.id,
            status: self.status,
            closed: self.closed,
            priority: self.priority,
            areas_hint: &self.areas_hint,
            created_at: self.created_at,
            rank,
            holds,
        }
    }
}

/// Which items to list. Every filter given must match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemFilter {
    /// Only items with this status.
    pub status: Option<ItemStatus>,
    /// Only items this member holds a claim on, live or stale.
    pub holder: Option<MemberId>,
    /// Only the item with this reference.
    pub external_ref: Option<ExternalRef>,
}

/// A stored grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantRecord {
    /// Its id.
    pub id: GrantId,
    /// What was granted.
    pub grant: Grant,
    /// When.
    pub created_at: OffsetDateTime,
    /// Who decided it: the holder, or yw on the holder's behalf and why.
    pub decided: GrantDecision,
}

/// A stored request for a grant, with whether yw left it to its holder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedGrantRecord {
    /// The request.
    pub asked: AskedGrant,
    /// Whether yw left it to its holder for good and no longer decides it on their behalf: a
    /// revoke between its asker and its holder in its area sticks, or its holder answered it before
    /// yw decided requests on holders' behalf. The holder still decides it, and it is settled
    /// once it closes as any other.
    pub left_to_holder: bool,
}

/// A stored announcement of a wide claim, with whether yw left it to its holder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WideAskRecord {
    /// The announcement.
    pub ask: WideAsk,
    /// Whether yw left it to its holder for good and never acknowledges it on their behalf: a
    /// revoke between the wide claim's member and its holder in one of its areas sticks, or its
    /// holder answered it before yw acknowledged announcements on holders' behalf. The holder
    /// may still acknowledge it, and it is settled once it closes as any other.
    pub left_to_holder: bool,
}

/// A conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadRecord {
    /// Its id.
    pub id: ThreadId,
    /// Its subject.
    pub subject: Subject,
    /// The work item it is about, if any.
    pub item: Option<ItemId>,
    /// Who started it: a member, or yw.
    pub author: Author,
    /// Whom it is addressed to.
    pub recipients: Recipients,
    /// When it started.
    pub created_at: OffsetDateTime,
}

/// The conversation yw keeps with the holder of one claim about that claim: at most one per
/// claim, and one claim per conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaimThread {
    /// The conversation.
    pub thread: ThreadId,
    /// The claim it is about.
    pub claim: ClaimInstance,
    /// When yw last told the holder, in this conversation, that the base moved under the claim's
    /// work; `None` while it never did.
    pub base_moved_told_at: Option<OffsetDateTime>,
}

/// One message of a conversation. Messages never change once written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRecord {
    /// Its id.
    pub id: MessageId,
    /// The thread.
    pub thread: ThreadId,
    /// Who wrote it: a member, or yw.
    pub author: Author,
    /// The label of the session it was written from.
    pub label: SessionLabel,
    /// Its text.
    pub body: Body,
    /// How much it asks for its recipients' attention.
    pub importance: Importance,
    /// Whether each of its recipients is asked to acknowledge it.
    pub ack_required: bool,
    /// When it was written.
    pub created_at: OffsetDateTime,
}

/// That a member read a message, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadMark {
    /// The reader.
    pub member: MemberId,
    /// When they read it.
    pub at: OffsetDateTime,
}

/// A thread with its message counts, as one reader sees them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadSummary {
    /// The thread.
    pub thread: ThreadRecord,
    /// How many messages it has.
    pub messages: u64,
    /// How many of them the reader has not read and did not write: always `unread_from_people`
    /// and `unread_from_dibs` together.
    pub unread: u64,
    /// How many of the unread ones a member wrote.
    pub unread_from_people: u64,
    /// How many of the unread ones yw wrote. What yw wrote in a thread started in the
    /// reader's name is the reader's own, and so never unread.
    pub unread_from_dibs: u64,
    /// How many of its messages members wrote, read or not, the reader's own included.
    pub from_people: u64,
    /// How many of its messages yw wrote, read or not, in whoever's name.
    pub from_dibs: u64,
    /// The member who wrote its newest message from people, the reader included, when a member
    /// wrote one.
    pub last_from: Option<MemberId>,
    /// The member who wrote its newest unread message from people, when there is one.
    pub last_unread_from: Option<MemberId>,
    /// When its newest message was written.
    pub last_message_at: Option<OffsetDateTime>,
    /// The message stored in it last.
    pub last_message: Option<MessageId>,
    /// The highest importance among its messages, read or not.
    pub importance: Importance,
    /// The highest importance among the unread ones: normal when none is unread.
    pub unread_importance: Importance,
}

/// Whose messages a mark of reading covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrittenBy {
    /// Every message, whoever wrote it.
    Anyone,
    /// Only what yw wrote.
    Dibs,
}

impl WrittenBy {
    /// Whether only what yw wrote is covered.
    pub const fn dibs_only(self) -> bool {
        matches!(self, Self::Dibs)
    }
}

/// The last times the history of an item tells of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemTimes {
    /// When something of it last changed.
    pub changed_at: OffsetDateTime,
    /// When it was last completed, also when somebody opened it again since.
    pub completed_at: Option<OffsetDateTime>,
}

/// An item completed, as the log records it: the item, the member who held it, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionRecord {
    /// The item.
    pub item: ItemId,
    /// The member whose claim completed it.
    pub member: MemberId,
    /// When.
    pub at: OffsetDateTime,
}

/// A browser session, kept as the hash of its id and bound to the token that opened it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiSessionRecord {
    /// The hash of the session id; unique among all browser sessions.
    pub hash: TokenHash,
    /// The member signed in.
    pub member: MemberId,
    /// The hash of the token that opened it.
    pub token: TokenHash,
    /// When it ends unless it is used before then.
    pub expires_at: OffsetDateTime,
}

/// An escalation: the message that asked the arbiters, what it is about, and whom it asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EscalationRecord {
    /// The message, written by yw, that asks for an acknowledgement.
    pub message: MessageId,
    /// Its thread.
    pub thread: ThreadId,
    /// What it is about.
    pub subject: EscalationSubject,
    /// The member who escalated; for one yw raised on its own, the member it is recorded for,
    /// one of its parties, who asked nothing.
    pub by: MemberId,
    /// Whether yw raised it on its own, nobody having asked.
    pub raised_by_dibs: bool,
    /// The pairs of colliding claims the order rule ties that yw put to its arbiters, each by
    /// its two work items, the lower first. A pair is put to one escalation once.
    pub ties: BTreeSet<[ItemId; 2]>,
    /// The arbiters it reached; one of them acknowledging it settles it.
    pub arbiters: BTreeSet<MemberId>,
    /// When.
    pub created_at: OffsetDateTime,
}

/// A member's channel of one kind, which they confirm with a code before yw tells them anything
/// there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelRecord {
    /// Whose channel it is.
    pub member: MemberId,
    /// Its kind; a member has at most one channel of each kind.
    pub kind: ChannelKind,
    /// Where it stands, with the address it has in that state.
    pub state: ChannelState,
    /// When its current code was drawn.
    pub created_at: OffsetDateTime,
}

/// Where a member's channel stands. A confirmed or broken channel always has its address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelState {
    /// Waiting for the member to give back its code.
    Pending {
        /// Where the code was sent: a Slack member or an email address. `None` for a Telegram
        /// link, whose chat is learned from the message that carries the code.
        address: Option<ChannelAddress>,
        /// The hash of the code; the code itself is never stored.
        code: TokenHash,
        /// When the code stops being valid.
        expires_at: OffsetDateTime,
        /// How many wrong codes were entered for it.
        tries_used: u32,
    },
    /// Confirmed: yw tells the member through it.
    Confirmed {
        /// The confirmed address.
        address: ChannelAddress,
        /// When it was confirmed.
        at: OffsetDateTime,
    },
    /// The channel answered that the address is gone: nothing more goes there until the member
    /// sets it again.
    Broken {
        /// The address that was confirmed.
        address: ChannelAddress,
        /// When it broke.
        at: OffsetDateTime,
        /// Why, as a short category yw wrote, never the channel's own text.
        reason: String,
    },
}

/// A message one of the server's bots sent. A chat counts its messages apart for each bot, so the
/// number alone names none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BotMessage {
    /// The bot that sent it, by the channel's own id.
    pub bot: u64,
    /// The message, in the bot's chat with the member.
    pub id: u64,
}

/// Delivery progress for one active run question on a confirmed member channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunQuestionDelivery {
    /// The member who owns the question and its channel.
    pub member: MemberId,
    /// The active hold for the question.
    pub hold: HoldId,
    /// The channel onto which it is sent.
    pub kind: ChannelKind,
    /// Identifies the confirmed link used for the send.
    pub confirmed_at: OffsetDateTime,
    /// The number of attempts reserved for sending.
    pub attempts: u32,
    /// When another attempt is due, or when the delivery succeeded if sent.
    pub next_try: OffsetDateTime,
    /// Whether the notification was accepted by the channel.
    pub sent: bool,
    /// The outgoing message a Telegram reply must reference.
    pub message: Option<BotMessage>,
}

impl RunQuestionDelivery {
    /// Whether a channel can receive run question notifications.
    pub const fn supports(kind: ChannelKind) -> bool {
        matches!(kind, ChannelKind::Email | ChannelKind::Telegram)
    }
}

/// A raised message a member may be told about, with what decides it that no other read gives
/// cheaply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaisedMessage {
    /// The message.
    pub message: MessageRecord,
    /// Its conversation.
    pub thread: ThreadRecord,
    /// Whether it carries a request for a grant, settled or not.
    pub asks_grant: bool,
    /// The arbiters of the escalation whose message it is, settled or open; `None` when it is the
    /// message of no escalation.
    pub escalation_arbiters: Option<BTreeSet<MemberId>>,
}

/// One thing a member is told about outside their sessions: at most one per member and subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationRecord {
    /// Its id.
    pub id: NotificationId,
    /// Whom it tells.
    pub member: MemberId,
    /// What it tells about.
    pub subject: NotifySubject,
    /// The conversation of what it tells about; it goes with that conversation.
    pub thread: ThreadId,
    /// When it was made.
    pub created_at: OffsetDateTime,
    /// Where it stands.
    pub state: NotificationState,
}

/// Where a notification stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationState {
    /// Still to be sent on some channel.
    Pending,
    /// No longer to be sent: what it tells about was seen or settled first.
    Withdrawn {
        /// When.
        at: OffsetDateTime,
    },
    /// Every channel's send is over, sent or given up.
    Done {
        /// When.
        at: OffsetDateTime,
    },
}

/// The sending of one notification on one kind of channel: at most one per notification and kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendRecord {
    /// The notification it sends.
    pub notification: NotificationId,
    /// The kind of the member's channel it goes to.
    pub kind: ChannelKind,
    /// Where it stands.
    pub state: SendState,
    /// How many times it was tried.
    pub attempts: u32,
    /// When it may be tried next.
    pub next_attempt_at: OffsetDateTime,
}

/// Where a send stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendState {
    /// Still to be sent.
    Pending,
    /// Sent, as part of one message to the channel.
    Sent {
        /// When.
        at: OffsetDateTime,
        /// The message it went out in.
        batch: BatchId,
    },
    /// Given up.
    Failed {
        /// When.
        at: OffsetDateTime,
        /// Why, as a short category yw wrote (`timeout`, `http 503`, `refused address`), never
        /// the channel's own text.
        reason: String,
    },
}

/// The sends due for one member on one kind of channel in one project, which go out together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SendGroup {
    /// The project.
    pub project: ProjectId,
    /// The member.
    pub member: MemberId,
    /// The kind of channel.
    pub kind: ChannelKind,
}

/// A send that is due, with the notification it sends and that notification's conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueSend {
    /// The send.
    pub send: SendRecord,
    /// Its notification.
    pub notification: NotificationRecord,
    /// The notification's conversation.
    pub thread: ThreadRecord,
}

/// When a conversation was last active, and the work item it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreadActivity {
    /// The thread.
    pub thread: ThreadId,
    /// The work item it is about, if any.
    pub item: Option<ItemId>,
    /// When its newest message was written, or when it started if it has none.
    pub last_activity: OffsetDateTime,
}

/// What removing a project's old events did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PrunedEvents {
    /// How many went.
    pub count: u64,
    /// The newest id among them, if any went.
    pub through: Option<EventId>,
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::*;

    #[test]
    fn a_project_that_moved_and_ends_is_closed_because_it_moved() {
        let slug = ProjectSlug::parse("widgets").unwrap();
        let open = ProjectRecord::new(ProjectId(1), slug, OffsetDateTime::UNIX_EPOCH);
        let ends = Ends::begun(OffsetDateTime::UNIX_EPOCH, None);
        let moved = Moved {
            at: OffsetDateTime::UNIX_EPOCH,
            to: None,
        };
        let ending = ProjectRecord {
            ends: Some(ends),
            ..open.clone()
        };
        let both = ProjectRecord {
            moved: Some(moved.clone()),
            ..ending.clone()
        };
        assert_eq!(open.closed(), None);
        assert_eq!(ending.closed(), Some(Closed::Ends(&ends)));
        assert_eq!(both.closed(), Some(Closed::Moved(&moved)));
    }

    fn session() -> SessionRecord {
        SessionRecord {
            id: SessionId(31),
            member: MemberId(11),
            host: HostName::parse("laptop").unwrap(),
            label: SessionLabel::parse("laptop/mcp").unwrap(),
            agent: AgentLabel::parse("agent").unwrap(),
            push: false,
            last_seen: OffsetDateTime::UNIX_EPOCH,
            ended_at: None,
        }
    }

    fn done_item(reference: &str) -> ItemRecord {
        let mut item = ItemRecord::new(
            ItemId(4),
            Some(ExternalRef::parse(reference).unwrap()),
            Title::parse("Refund rounding").unwrap(),
            ItemRepository::Unnamed,
            MemberId(11),
            OffsetDateTime::UNIX_EPOCH,
        );
        item.status = ItemStatus::Done;
        item
    }

    #[test]
    fn a_done_item_comes_back_only_when_a_repository_the_tracker_reads_holds_its_open_issue() {
        let document: yw_domain::settings::SettingsDocument = serde_json::from_str(
            r#"{
                "repos": [{"id": "widgets", "remote": "https://github.com/acme/widgets"}],
                "tracker": {"kind": "github",
                            "board": {"owner": "acme", "number": 3, "owner_type": "organization"},
                            "repos": ["acme/widgets"], "default_repo": "acme/widgets",
                            "reader": "alice"}
            }"#,
        )
        .unwrap();
        let settings = yw_domain::settings::ProjectSettings::parse(
            &document,
            &yw_domain::hot_rule::HotRuleRegistry::standard(),
        )
        .unwrap();
        let tracker = settings.tracker();
        let shut = Err(ItemShut {
            status: ItemStatus::Done,
        });
        let rows = [
            ("gh:acme/widgets#7", tracker, Ok(ClaimOpening::Reopens)),
            ("gh:acme/gadgets#7", tracker, shut),
            ("gh:acme/widgets#7", None, shut),
        ];
        for (reference, tracker, expected) in rows {
            assert_eq!(
                done_item(reference).claim_opening(tracker),
                expected,
                "{reference}, tracker {}",
                tracker.is_some()
            );
        }
        let mut closed = done_item("gh:acme/widgets#7");
        closed.closed = true;
        assert_eq!(closed.claim_opening(tracker), shut);
    }

    #[test]
    fn a_session_ends_and_is_opened_again_by_being_seen() {
        let start = OffsetDateTime::UNIX_EPOCH;
        let mut session = session();
        assert!(session.is_open(), "a registered session starts open");
        session.end(start + Duration::minutes(5));
        assert!(!session.is_open());
        assert_eq!(session.ended_at, Some(start + Duration::minutes(5)));
        assert_eq!(session.last_seen, start, "ending is no sign of life");
        session.seen(start + Duration::minutes(9));
        assert!(session.is_open());
        assert_eq!(session.last_seen, start + Duration::minutes(9));
    }
}
