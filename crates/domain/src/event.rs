//! The published event language: one record per state change, appended to the project's log.
//!
//! The log is read by every member and by integrations, while a conversation is readable only by
//! its author and recipients, so thread and message events carry ids and the author — never a
//! subject or a body. Readers fetch content through reads that apply the visibility rule.

mod areas;
mod branches;
mod candidates;
mod claims;
mod documents;
mod items;
mod machines;
mod people;
mod reviews;
mod rules;
mod slots;
mod subjects;
mod threads;
mod words;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::ids::{EventId, ItemId, MemberId, ProjectId};
use crate::retention::PruneCounts;

pub use areas::{
    AreaPassing, AreasHandedOn, AreasReturned, GrantEnd, GrantRevoked, Granted, Reserved,
    WaitWithdrawn, WideClaimed, WideGrantedByAck,
};
pub use branches::{BranchRecorded, FootprintChanged, OverlapFound, OverlapOrdered};
pub use candidates::CandidateMoved;
pub use claims::{
    ClaimNarrowed, ClaimOwner, ClaimPassed, Claimed, Completed, CompletedByClose, CompletedByMerge,
    ForceReleased, ItemReopened, Released, ReleasedStale, Renewed, TakenOver,
};
pub use documents::DocumentChanged;
pub use items::{
    AuthoredNote, DependencyAdded, DependencyRemoved, EvidenceGiven, HandledFile, HoldLifted,
    HoldSet, ItemChanged, ItemCreated, ItemDropped, ItemMoved, ItemPublished, ItemUpdated,
    LabelChanged, Linked, NoteAdded, NoteReacted, QaTold, StageChanged, Unlinked,
};
pub use machines::{
    FeedbackGiven, HookReported, RunMoved, WorktreeReleaseCause, WorktreeReleased, WorktreeTaken,
};
pub use people::{
    InvitationMade, InvitationWithdrawn, MemberJoined, MemberRoleChanged, ProjectChanged,
    ProjectEnding, ProjectKept,
};
pub use reviews::{
    PrHeadChanged, PrMerged, PrReported, PrStateReported, ReviewEnded, ReviewStarted,
};
pub use rules::Audience;
pub use slots::{
    ForceCause, SlotForceReleased, SlotMember, SlotQueued, SlotReleased, SlotStallTakenOver,
    SlotTaken,
};
pub use threads::{
    Acked, Escalated, MessagePosted, ThreadDeleted, ThreadStarted, UnescalatedReason,
    YieldUnescalated,
};

/// One entry of a project's log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// Its position; later events have larger ids.
    pub id: EventId,
    /// The project.
    pub project: ProjectId,
    /// When it happened.
    pub at: OffsetDateTime,
    /// What happened.
    pub kind: EventKind,
}

/// What happened. Serialised as `{"kind": "<name>", "payload": {…}}`, `<name>` being
/// [`EventKind::name`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "payload", rename_all = "snake_case")]
pub enum EventKind {
    /// A work item was created.
    ItemCreated(ItemCreated),
    /// A member claimed a free item.
    Claimed(Claimed),
    /// A member claimed an item they already held.
    Renewed(Renewed),
    /// A member took over another member's stale claim.
    TakenOver(TakenOver),
    /// The holder released their claim.
    Released(Released),
    /// The holder completed their claim.
    Completed(Completed),
    /// A completed item was claimed again, because the tracker it is imported from still had it
    /// open.
    ItemReopened(ItemReopened),
    /// An admin ended a claim.
    ForceReleased(ForceReleased),
    /// The server released a working claim that went the project's `release_after` without a
    /// sign of its own work; the item is open again.
    ReleasedStale(ReleasedStale),
    /// The server gave back areas of a live claim that went the project's `idle_area_after` with
    /// no sign of the claim's work in them; the claim holds them no more.
    AreasReturned(AreasReturned),
    /// An import moved a claim's item into a tracker state the project's `free_areas_at` lists;
    /// the claim gave every area it held or waited for up and keeps the item.
    AreasHandedOn(AreasHandedOn),
    /// A claim gained areas or shared paths through an edit check. Appended only when something
    /// was actually added.
    Reserved(Reserved),
    /// A holder granted another member edits in an area.
    Granted(Granted),
    /// A grant ended.
    GrantRevoked(GrantRevoked),
    /// A conversation started.
    ThreadStarted(ThreadStarted),
    /// A message was posted.
    MessagePosted(MessagePosted),
    /// The project's settings changed.
    SettingsChanged(SettingsChanged),
    /// A work item's facts changed: its title, hint, priority, tracker state, source or whether its
    /// tracker closed it. Appended only when one of them actually changed.
    ItemUpdated(ItemUpdated),
    /// A work item became blocked by another.
    DependencyAdded(DependencyAdded),
    /// A work item stopped being blocked by another.
    DependencyRemoved(DependencyRemoved),
    /// A recipient acknowledged a message.
    Acked(Acked),
    /// A claim became wide, or its wide scope grew: its member announces a change over these
    /// areas, holding none of them.
    WideClaimed(WideClaimed),
    /// A holder, or yw on the holder's behalf, acknowledged a wide claim's announcement, and that
    /// granted the wide claim's member edits in one of the holder's areas.
    WideGrantedByAck(WideGrantedByAck),
    /// A member took a free slot, or one offered to them.
    SlotTaken(SlotTaken),
    /// The holder took their slot again, moving its expiry.
    SlotRenewed(SlotMember),
    /// A member joined a slot group's queue.
    SlotQueued(SlotQueued),
    /// A waiter left a queue, gave up an offer, or was removed after waiting too long without a
    /// sign of life.
    SlotLeft(SlotMember),
    /// A slot was offered to the first member of its group's queue.
    SlotOffered(SlotMember),
    /// An offer lapsed untaken; its member is out of the queue.
    SlotOfferLapsed(SlotMember),
    /// The holder released a slot.
    SlotReleased(SlotReleased),
    /// A hold reached its expiry.
    SlotExpired(SlotMember),
    /// An admin ended a hold, or a settings change removed a slot that had a hold, a waiter or an
    /// offer.
    SlotForceReleased(SlotForceReleased),
    /// A hold kept by a run's heartbeats went without them too long.
    SlotStalled(SlotMember),
    /// A stalled hold's run sent a heartbeat again.
    SlotResumed(SlotMember),
    /// A member took over another member's stalled hold.
    SlotStallTakenOver(SlotStallTakenOver),
    /// A member asked the project's arbiters to settle a dispute.
    Escalated(Escalated),
    /// A member was removed from the project; what they held was released before.
    MemberRemoved(MemberRemoved),
    /// The project got another name or another colour.
    ProjectChanged(ProjectChanged),
    /// A person of the project got another role.
    MemberRoleChanged(MemberRoleChanged),
    /// Somebody became a member of the project.
    MemberJoined(MemberJoined),
    /// An invitation into the project was made.
    InvitationMade(InvitationMade),
    /// An invitation into the project was taken back.
    InvitationWithdrawn(InvitationWithdrawn),
    /// The project takes no changes any more, and is deleted when its time runs out.
    ProjectEnding(ProjectEnding),
    /// The project is not deleted after all, and takes changes again.
    ProjectKept(ProjectKept),
    /// The daily retention removed what was past its date.
    Pruned(Pruned),
    /// An admin deleted a conversation at once.
    ThreadDeleted(ThreadDeleted),
    /// A claim's holder recorded a pull request on it; the claim is in review of these.
    ReviewStarted(ReviewStarted),
    /// A pull request a claim in review recorded was merged.
    PrMerged(PrMerged),
    /// A pull request a claim in review recorded was closed without being merged.
    PrClosed(PrReported),
    /// A claim's holder removed a pull request they had recorded.
    PrDropped(PrReported),
    /// A claim's last recorded pull request left it and its holder works on it again.
    ReviewEnded(ReviewEnded),
    /// The merge of a claim's last recorded pull request completed it; the item is done.
    CompletedByMerge(CompletedByMerge),
    /// The tracker closed a claim's item and the server completed the claim; the item is done.
    CompletedByClose(CompletedByClose),
    /// A claim's work was seen on a branch of a repository it did not record there before.
    BranchRecorded(BranchRecorded),
    /// An integration reported what a claim's branch changes, and it differs from the report
    /// before.
    FootprintChanged(FootprintChanged),
    /// The radar found an overlap it had not announced: its message went to the holders it
    /// concerns.
    OverlapFound(OverlapFound),
    /// yw stored an order for a collision: when it was found, or when which claim lands first
    /// changed, or the order became or stopped being a tie.
    OverlapOrdered(OverlapOrdered),
    /// A debt claim's holder was asked to hand an area over to the feature claim that waits for
    /// it.
    YieldRequested(AreaPassing),
    /// An area moved from a debt claim to the feature claim that waited for it.
    AreaHandedOver(AreaPassing),
    /// A claim's holder gave areas of it up.
    ClaimNarrowed(ClaimNarrowed),
    /// A claim passed to a run of its member, or back from it.
    ClaimPassed(ClaimPassed),
    /// A claim stopped waiting for an area it was not handed; the debt holder asked was told that
    /// the request no longer stands.
    WaitWithdrawn(WaitWithdrawn),
    /// A request to hand an area over waited past the project's limit and could not be escalated.
    YieldUnescalated(YieldUnescalated),
    /// A member's machine reported a day's counts that differ from those kept for it. Seen by
    /// admins and by that member only.
    HookReported(HookReported),
    /// A member's agent said what it thought of a refusal, or that it resolved a conflict by hand.
    /// Seen by admins and by that member only.
    FeedbackGiven(FeedbackGiven),
    /// An integration reported that a pull request stopped, or started again, merging cleanly.
    PrStateReported(PrStateReported),
    /// A pull request of an item, open or merged, is at another commit than yw knew, or is open again.
    PrHeadChanged(PrHeadChanged),
    /// A session or one of its agents took a worktree of its member's pool. Seen by every member,
    /// as every member's board shows the hold.
    WorktreeTaken(WorktreeTaken),
    /// A worktree hold ended. Seen by every member, as every member's board shows the hold.
    WorktreeReleased(WorktreeReleased),
    /// A managed run got further, was held up, works on other items than before, changed another number
    /// of files or lines, or told its member something new of its sessions, of its turns or of how its
    /// pull request went apart from it. Seen by every member, as every member's board shows where the
    /// run stands and how much it changed.
    RunMoved(RunMoved),
    /// A candidate was proposed, or its proposal stands elsewhere than before.
    CandidateMoved(CandidateMoved),
    /// A document of the project got a version, or a conflict of it appeared or was settled without one.
    /// Seen by the people of the project and their agents alone.
    DocumentChanged(DocumentChanged),
    /// An item's fields changed, each with its value before and after.
    ItemChanged(ItemChanged),
    /// An item moved in the queue.
    ItemMoved(ItemMoved),
    /// A member held an item.
    HoldSet(HoldSet),
    /// A hold on an item was lifted.
    HoldLifted(HoldLifted),
    /// A note was written on an item.
    NoteAdded(NoteAdded),
    /// The author of a note changed what it says.
    NoteChanged(AuthoredNote),
    /// The author of a note deleted it.
    NoteRemoved(AuthoredNote),
    /// A member reacted to a note, or took a reaction back.
    NoteReacted(NoteReacted),
    /// A member attached a file to an item.
    FileAttached(HandledFile),
    /// A member removed a file of an item, or of a note on it.
    FileRemoved(HandledFile),
    /// A member linked one item to another.
    Linked(Linked),
    /// A member took a link between two items back.
    Unlinked(Unlinked),
    /// An item was dropped.
    ItemDropped(ItemDropped),
    /// A member moved a claimed item's stage.
    StageChanged(StageChanged),
    /// Evidence was given on an item.
    EvidenceGiven(EvidenceGiven),
    /// A member told what a check of an item's work came to.
    QaTold(QaTold),
    /// An item got an issue in the tracker.
    ItemPublished(ItemPublished),
    /// A member made, renamed, recoloured or deleted a label of the project.
    LabelChanged(LabelChanged),
}

impl EventKind {
    /// The stable name of the kind, as serialised (`item_created`, `claimed`, …).
    pub const fn name(&self) -> &'static str {
        match self {
            Self::ItemCreated(_) => "item_created",
            Self::Claimed(_) => "claimed",
            Self::Renewed(_) => "renewed",
            Self::TakenOver(_) => "taken_over",
            Self::Released(_) => "released",
            Self::Completed(_) => "completed",
            Self::ItemReopened(_) => "item_reopened",
            Self::ForceReleased(_) => "force_released",
            Self::ReleasedStale(_) => "released_stale",
            Self::AreasReturned(_) => "areas_returned",
            Self::AreasHandedOn(_) => "areas_handed_on",
            Self::Reserved(_) => "reserved",
            Self::Granted(_) => "granted",
            Self::GrantRevoked(_) => "grant_revoked",
            Self::ThreadStarted(_) => "thread_started",
            Self::MessagePosted(_) => "message_posted",
            Self::SettingsChanged(_) => "settings_changed",
            Self::ItemUpdated(_) => "item_updated",
            Self::DependencyAdded(_) => "dependency_added",
            Self::DependencyRemoved(_) => "dependency_removed",
            Self::Acked(_) => "acked",
            Self::WideClaimed(_) => "wide_claimed",
            Self::WideGrantedByAck(_) => "wide_granted_by_ack",
            Self::SlotTaken(_) => "slot_taken",
            Self::SlotRenewed(_) => "slot_renewed",
            Self::SlotQueued(_) => "slot_queued",
            Self::SlotLeft(_) => "slot_left",
            Self::SlotOffered(_) => "slot_offered",
            Self::SlotOfferLapsed(_) => "slot_offer_lapsed",
            Self::SlotReleased(_) => "slot_released",
            Self::SlotExpired(_) => "slot_expired",
            Self::SlotForceReleased(_) => "slot_force_released",
            Self::SlotStalled(_) => "slot_stalled",
            Self::SlotResumed(_) => "slot_resumed",
            Self::SlotStallTakenOver(_) => "slot_stall_taken_over",
            Self::Escalated(_) => "escalated",
            Self::MemberRemoved(_) => "member_removed",
            Self::ProjectChanged(_) => "project_changed",
            Self::MemberRoleChanged(_) => "member_role_changed",
            Self::MemberJoined(_) => "member_joined",
            Self::InvitationMade(_) => "invitation_made",
            Self::InvitationWithdrawn(_) => "invitation_withdrawn",
            Self::ProjectEnding(_) => "project_ending",
            Self::ProjectKept(_) => "project_kept",
            Self::Pruned(_) => "pruned",
            Self::ThreadDeleted(_) => "thread_deleted",
            Self::ReviewStarted(_) => "review_started",
            Self::PrMerged(_) => "pr_merged",
            Self::PrClosed(_) => "pr_closed",
            Self::PrDropped(_) => "pr_dropped",
            Self::ReviewEnded(_) => "review_ended",
            Self::CompletedByMerge(_) => "completed_by_merge",
            Self::CompletedByClose(_) => "completed_by_close",
            Self::BranchRecorded(_) => "branch_recorded",
            Self::FootprintChanged(_) => "footprint_changed",
            Self::OverlapFound(_) => "overlap_found",
            Self::OverlapOrdered(_) => "overlap_ordered",
            Self::YieldRequested(_) => "yield_requested",
            Self::AreaHandedOver(_) => "area_handed_over",
            Self::ClaimNarrowed(_) => "claim_narrowed",
            Self::ClaimPassed(_) => "claim_passed",
            Self::WaitWithdrawn(_) => "wait_withdrawn",
            Self::YieldUnescalated(_) => "yield_unescalated",
            Self::HookReported(_) => "hook_reported",
            Self::FeedbackGiven(_) => "feedback_given",
            Self::PrStateReported(_) => "pr_state_reported",
            Self::PrHeadChanged(_) => "pr_head_changed",
            Self::WorktreeTaken(_) => "worktree_taken",
            Self::WorktreeReleased(_) => "worktree_released",
            Self::RunMoved(_) => "run_moved",
            Self::CandidateMoved(_) => "candidate_moved",
            Self::DocumentChanged(_) => "document_changed",
            Self::ItemChanged(_) => "item_changed",
            Self::ItemMoved(_) => "item_moved",
            Self::HoldSet(_) => "hold_set",
            Self::HoldLifted(_) => "hold_lifted",
            Self::NoteAdded(_) => "note_added",
            Self::NoteChanged(_) => "note_changed",
            Self::NoteRemoved(_) => "note_removed",
            Self::NoteReacted(_) => "note_reacted",
            Self::FileAttached(_) => "file_attached",
            Self::FileRemoved(_) => "file_removed",
            Self::Linked(_) => "linked",
            Self::Unlinked(_) => "unlinked",
            Self::ItemDropped(_) => "item_dropped",
            Self::StageChanged(_) => "stage_changed",
            Self::EvidenceGiven(_) => "evidence_given",
            Self::QaTold(_) => "qa_told",
            Self::ItemPublished(_) => "item_published",
            Self::LabelChanged(_) => "label_changed",
        }
    }

    /// The item done and the member whose claim completed it, for the kinds that complete a claim:
    /// by its holder, by the merge of its last pull request, or by the tracker closing its item.
    pub const fn completion(&self) -> Option<(ItemId, MemberId)> {
        match self {
            Self::Completed(Completed { item, member })
            | Self::CompletedByMerge(CompletedByMerge { item, member })
            | Self::CompletedByClose(CompletedByClose { item, member }) => Some((*item, *member)),
            Self::ItemCreated(_)
            | Self::Claimed(_)
            | Self::Renewed(_)
            | Self::TakenOver(_)
            | Self::Released(_)
            | Self::ItemReopened(_)
            | Self::ForceReleased(_)
            | Self::ReleasedStale(_)
            | Self::AreasReturned(_)
            | Self::AreasHandedOn(_)
            | Self::Reserved(_)
            | Self::Granted(_)
            | Self::GrantRevoked(_)
            | Self::ThreadStarted(_)
            | Self::MessagePosted(_)
            | Self::SettingsChanged(_)
            | Self::ItemUpdated(_)
            | Self::DependencyAdded(_)
            | Self::DependencyRemoved(_)
            | Self::Acked(_)
            | Self::WideClaimed(_)
            | Self::WideGrantedByAck(_)
            | Self::SlotTaken(_)
            | Self::SlotRenewed(_)
            | Self::SlotQueued(_)
            | Self::SlotLeft(_)
            | Self::SlotOffered(_)
            | Self::SlotOfferLapsed(_)
            | Self::SlotReleased(_)
            | Self::SlotExpired(_)
            | Self::SlotForceReleased(_)
            | Self::SlotStalled(_)
            | Self::SlotResumed(_)
            | Self::SlotStallTakenOver(_)
            | Self::Escalated(_)
            | Self::MemberRemoved(_)
            | Self::ProjectChanged(_)
            | Self::MemberRoleChanged(_)
            | Self::MemberJoined(_)
            | Self::InvitationMade(_)
            | Self::InvitationWithdrawn(_)
            | Self::ProjectEnding(_)
            | Self::ProjectKept(_)
            | Self::Pruned(_)
            | Self::ThreadDeleted(_)
            | Self::ReviewStarted(_)
            | Self::PrMerged(_)
            | Self::PrClosed(_)
            | Self::PrDropped(_)
            | Self::ReviewEnded(_)
            | Self::BranchRecorded(_)
            | Self::FootprintChanged(_)
            | Self::OverlapFound(_)
            | Self::OverlapOrdered(_)
            | Self::YieldRequested(_)
            | Self::AreaHandedOver(_)
            | Self::ClaimNarrowed(_)
            | Self::ClaimPassed(_)
            | Self::WaitWithdrawn(_)
            | Self::YieldUnescalated(_)
            | Self::HookReported(_)
            | Self::FeedbackGiven(_)
            | Self::PrStateReported(_)
            | Self::PrHeadChanged(_)
            | Self::WorktreeTaken(_)
            | Self::WorktreeReleased(_)
            | Self::RunMoved(_)
            | Self::CandidateMoved(_)
            | Self::DocumentChanged(_)
            | Self::ItemChanged(_)
            | Self::ItemMoved(_)
            | Self::HoldSet(_)
            | Self::HoldLifted(_)
            | Self::NoteAdded(_)
            | Self::NoteChanged(_)
            | Self::NoteRemoved(_)
            | Self::NoteReacted(_)
            | Self::FileAttached(_)
            | Self::FileRemoved(_)
            | Self::Linked(_)
            | Self::Unlinked(_)
            | Self::ItemDropped(_)
            | Self::StageChanged(_)
            | Self::EvidenceGiven(_)
            | Self::QaTold(_)
            | Self::ItemPublished(_)
            | Self::LabelChanged(_) => None,
        }
    }

    /// The names of the kinds [`EventKind::completion`] answers for.
    pub const COMPLETION_NAMES: [&'static str; 3] =
        ["completed", "completed_by_merge", "completed_by_close"];
}

/// The project's settings changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsChanged {
    /// Who changed them.
    pub by: MemberId,
}

/// A member was removed from the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberRemoved {
    /// The member.
    pub member: MemberId,
    /// The admin who removed them; `None` when the service's operator did it from the server's
    /// command line.
    pub by: Option<MemberId>,
}

/// The daily retention removed what was past its date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pruned {
    /// How much of each kind went.
    pub counts: PruneCounts,
}

#[cfg(test)]
mod created_tests;
#[cfg(test)]
mod history_tests;
#[cfg(test)]
pub(crate) mod samples;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod words_tests;
