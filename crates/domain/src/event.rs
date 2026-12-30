//! The published event language: one record per state change, appended to the project's log.
//!
//! The log is read by every member and by integrations, while a conversation is readable only by
//! its author and recipients, so thread and message events carry ids and the author — never a
//! subject or a body. Readers fetch content through reads that apply the visibility rule.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::area::QualifiedArea;
use crate::commit::CommitSha;
use crate::escalation::EscalationSubject;
use crate::grant::GrantDecision;
use crate::handover::WithdrawReason;
use crate::ids::{
    EventId, FileId, GrantId, HoldId, ItemId, MemberId, MessageId, NoteId, ProjectId, SessionId,
    ThreadId,
};
use crate::item::{
    ChangeReason, DropReason, EvidenceDigest, ExternalRef, FieldChange, FileName, HoldKind,
    HoldText, LiftReason, LinkKind, QaResult, QaSummary, Rank, Reaction, SourceStatus, Stage,
    Title,
};
use crate::label::{LabelChange, LabelName};
use crate::paths::RepoPath;
use crate::radar::{BranchName, BranchSourceKind, Overlap, OverlapKind, OverlapOrder};
use crate::repo::RepoId;
use crate::report::{DayCounts, Feedback, FeedbackReason, ReportDay};
use crate::retention::PruneCounts;
use crate::review::PrRef;
use crate::run::{KeptRun, RunKey, RunState};
use crate::session::HostName;
use crate::slot::{Purpose, RunExit, SlotName};
use crate::worktree::{HolderKind, WorktreeName};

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

    /// The items whose history the event belongs to: the item it is about, and the second item
    /// of a link, a dependency, a drop into another item, a collision or an area passing between
    /// two claims. Each item once, the one it is about first.
    pub fn items(&self) -> Vec<ItemId> {
        let named: Vec<ItemId> = match self {
            Self::ItemCreated(ItemCreated { item, .. })
            | Self::Claimed(Claimed { item, .. })
            | Self::Renewed(Renewed { item, .. })
            | Self::TakenOver(TakenOver { item, .. })
            | Self::Released(Released { item, .. })
            | Self::Completed(Completed { item, .. })
            | Self::ItemReopened(ItemReopened { item, .. })
            | Self::ForceReleased(ForceReleased { item, .. })
            | Self::ReleasedStale(ReleasedStale { item, .. })
            | Self::AreasReturned(AreasReturned { item, .. })
            | Self::AreasHandedOn(AreasHandedOn { item, .. })
            | Self::Reserved(Reserved { item, .. })
            | Self::Granted(Granted { item, .. })
            | Self::GrantRevoked(GrantRevoked { item, .. })
            | Self::ItemUpdated(ItemUpdated { item, .. })
            | Self::WideClaimed(WideClaimed { item, .. })
            | Self::WideGrantedByAck(WideGrantedByAck { item, .. })
            | Self::ReviewStarted(ReviewStarted { item, .. })
            | Self::PrMerged(PrMerged { item, .. })
            | Self::PrClosed(PrReported { item, .. })
            | Self::PrDropped(PrReported { item, .. })
            | Self::ReviewEnded(ReviewEnded { item, .. })
            | Self::CompletedByMerge(CompletedByMerge { item, .. })
            | Self::CompletedByClose(CompletedByClose { item, .. })
            | Self::BranchRecorded(BranchRecorded { item, .. })
            | Self::FootprintChanged(FootprintChanged { item, .. })
            | Self::ClaimNarrowed(ClaimNarrowed { item, .. })
            | Self::ClaimPassed(ClaimPassed { item, .. })
            | Self::ItemChanged(ItemChanged { item, .. })
            | Self::ItemMoved(ItemMoved { item, .. })
            | Self::HoldSet(HoldSet { item, .. })
            | Self::HoldLifted(HoldLifted { item, .. })
            | Self::NoteAdded(NoteAdded { item, .. })
            | Self::NoteChanged(AuthoredNote { item, .. })
            | Self::NoteRemoved(AuthoredNote { item, .. })
            | Self::FileAttached(HandledFile { item, .. })
            | Self::FileRemoved(HandledFile { item, .. })
            | Self::StageChanged(StageChanged { item, .. })
            | Self::EvidenceGiven(EvidenceGiven { item, .. })
            | Self::QaTold(QaTold { item, .. })
            | Self::ItemPublished(ItemPublished { item, .. }) => vec![*item],
            Self::ThreadStarted(e) => e.item.into_iter().collect(),
            Self::Escalated(e) => e.subject.item().into_iter().collect(),
            Self::DependencyAdded(DependencyAdded {
                item, blocked_by, ..
            })
            | Self::DependencyRemoved(DependencyRemoved {
                item, blocked_by, ..
            }) => vec![*item, *blocked_by],
            Self::Linked(e) => vec![e.from, e.to],
            Self::Unlinked(e) => vec![e.from, e.to],
            Self::ItemDropped(e) => [Some(e.item), e.into].into_iter().flatten().collect(),
            Self::OverlapFound(OverlapFound { items, .. })
            | Self::OverlapOrdered(OverlapOrdered { items, .. }) => items.iter().copied().collect(),
            Self::YieldRequested(AreaPassing { from, to, .. })
            | Self::AreaHandedOver(AreaPassing { from, to, .. })
            | Self::WaitWithdrawn(WaitWithdrawn { from, to, .. })
            | Self::YieldUnescalated(YieldUnescalated { from, to, .. }) => vec![*to, *from],
            Self::MessagePosted(_)
            | Self::SettingsChanged(_)
            | Self::LabelChanged(_)
            | Self::Acked(_)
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
            | Self::HookReported(_)
            | Self::FeedbackGiven(_)
            | Self::PrStateReported(_)
            | Self::PrHeadChanged(_)
            | Self::WorktreeTaken(_)
            | Self::WorktreeReleased(_)
            | Self::RunMoved(_)
            | Self::NoteReacted(_) => Vec::new(),
        };
        let mut items = Vec::with_capacity(named.len());
        for item in named {
            if !items.contains(&item) {
                items.push(item);
            }
        }
        items
    }

    /// Whether the event is kept for good rather than pruned with the rest of the log: an item's
    /// history is — its creation and field changes, its order, holds, notes, files, links, drop, stage
    /// moves, evidence, publication and dependencies, the lifecycle of the claims on it, and every
    /// event its pull requests are read from, so that a pull request reads the same after the
    /// retention as before. What became of a label is kept with it, as that history goes on naming a
    /// label the way it was called then. Heartbeat-like kinds (a renewal, slots, footprints, reports) and a
    /// reaction to a note are not.
    pub const fn kept(&self) -> bool {
        match self {
            Self::ItemCreated(_)
            | Self::ItemUpdated(_)
            | Self::ItemChanged(_)
            | Self::ItemMoved(_)
            | Self::HoldSet(_)
            | Self::HoldLifted(_)
            | Self::NoteAdded(_)
            | Self::NoteChanged(_)
            | Self::NoteRemoved(_)
            | Self::FileAttached(_)
            | Self::FileRemoved(_)
            | Self::Linked(_)
            | Self::Unlinked(_)
            | Self::ItemDropped(_)
            | Self::StageChanged(_)
            | Self::EvidenceGiven(_)
            | Self::QaTold(_)
            | Self::ItemPublished(_)
            | Self::LabelChanged(_)
            | Self::DependencyAdded(_)
            | Self::DependencyRemoved(_)
            | Self::Claimed(_)
            | Self::Released(_)
            | Self::Completed(_)
            | Self::CompletedByMerge(_)
            | Self::CompletedByClose(_)
            | Self::ReviewStarted(_)
            | Self::ReviewEnded(_)
            | Self::PrMerged(_)
            | Self::PrClosed(_)
            | Self::PrDropped(_)
            | Self::ItemReopened(_)
            | Self::TakenOver(_)
            | Self::ForceReleased(_)
            | Self::ReleasedStale(_)
            | Self::AreasHandedOn(_)
            | Self::ClaimPassed(_) => true,
            Self::Renewed(_)
            | Self::AreasReturned(_)
            | Self::Reserved(_)
            | Self::Granted(_)
            | Self::GrantRevoked(_)
            | Self::ThreadStarted(_)
            | Self::MessagePosted(_)
            | Self::SettingsChanged(_)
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
            | Self::BranchRecorded(_)
            | Self::FootprintChanged(_)
            | Self::OverlapFound(_)
            | Self::OverlapOrdered(_)
            | Self::YieldRequested(_)
            | Self::AreaHandedOver(_)
            | Self::ClaimNarrowed(_)
            | Self::WaitWithdrawn(_)
            | Self::YieldUnescalated(_)
            | Self::HookReported(_)
            | Self::FeedbackGiven(_)
            | Self::PrStateReported(_)
            | Self::PrHeadChanged(_)
            | Self::WorktreeTaken(_)
            | Self::WorktreeReleased(_)
            | Self::RunMoved(_)
            | Self::NoteReacted(_) => false,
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

    /// Every member the event names.
    pub fn members(&self) -> BTreeSet<MemberId> {
        let named: Vec<Option<MemberId>> = match self {
            Self::ItemCreated(e) => vec![Some(e.by)],
            Self::Claimed(e) => vec![Some(e.member)],
            Self::Renewed(e) => vec![Some(e.member)],
            Self::TakenOver(e) => vec![Some(e.member), Some(e.previous)],
            Self::Released(e) => vec![Some(e.member)],
            Self::Completed(e) => vec![Some(e.member)],
            Self::ItemReopened(e) => vec![Some(e.by)],
            Self::ForceReleased(e) => vec![Some(e.member), e.by],
            Self::ReleasedStale(e) => vec![Some(e.member)],
            Self::AreasReturned(e) => vec![Some(e.member)],
            Self::AreasHandedOn(e) => vec![Some(e.member)],
            Self::Reserved(e) => vec![Some(e.member)],
            Self::Granted(e) => vec![Some(e.from), Some(e.to)],
            Self::GrantRevoked(e) => vec![Some(e.from), Some(e.to), e.by],
            Self::ThreadStarted(e) => vec![e.author],
            Self::MessagePosted(e) => vec![e.author],
            Self::SettingsChanged(e) => vec![Some(e.by)],
            Self::LabelChanged(e) => vec![Some(e.by)],
            Self::ItemUpdated(e) => vec![Some(e.by)],
            Self::DependencyAdded(e) => vec![Some(e.by)],
            Self::DependencyRemoved(e) => vec![Some(e.by)],
            Self::Acked(e) => vec![Some(e.by)],
            Self::WideClaimed(e) => vec![Some(e.member)],
            Self::WideGrantedByAck(e) => vec![Some(e.by), Some(e.to)],
            Self::SlotTaken(e) => vec![Some(e.member)],
            Self::SlotQueued(e) => vec![Some(e.member)],
            Self::SlotReleased(e) => vec![Some(e.member)],
            Self::SlotRenewed(e)
            | Self::SlotLeft(e)
            | Self::SlotOffered(e)
            | Self::SlotOfferLapsed(e)
            | Self::SlotExpired(e)
            | Self::SlotStalled(e)
            | Self::SlotResumed(e) => vec![Some(e.member)],
            Self::SlotForceReleased(e) => vec![Some(e.member), e.by],
            Self::SlotStallTakenOver(e) => vec![Some(e.member), Some(e.previous)],
            Self::Escalated(e) => vec![Some(e.by)],
            Self::MemberRemoved(e) => vec![Some(e.member), e.by],
            Self::ProjectChanged(e) => vec![e.by],
            Self::MemberRoleChanged(e) => vec![Some(e.member), Some(e.by)],
            Self::MemberJoined(e) => vec![Some(e.member), e.invited_by],
            Self::InvitationMade(e) => vec![Some(e.by)],
            Self::InvitationWithdrawn(e) => vec![Some(e.by)],
            Self::ProjectEnding(e) => vec![e.by],
            Self::ProjectKept(e) => vec![e.by],
            Self::Pruned(_) => Vec::new(),
            Self::ThreadDeleted(e) => vec![e.by],
            Self::ReviewStarted(e) => vec![Some(e.member)],
            Self::PrMerged(e) => vec![Some(e.member)],
            Self::PrClosed(e) | Self::PrDropped(e) => vec![Some(e.member)],
            Self::ReviewEnded(e) => vec![Some(e.member), e.by],
            Self::CompletedByMerge(e) => vec![Some(e.member)],
            Self::CompletedByClose(e) => vec![Some(e.member)],
            Self::BranchRecorded(e) => vec![Some(e.member)],
            Self::FootprintChanged(e) => vec![Some(e.member)],
            Self::OverlapFound(_)
            | Self::OverlapOrdered(_)
            | Self::YieldRequested(_)
            | Self::AreaHandedOver(_)
            | Self::WaitWithdrawn(_)
            | Self::YieldUnescalated(_)
            | Self::PrStateReported(_)
            | Self::PrHeadChanged(_) => Vec::new(),
            Self::ClaimNarrowed(e) => vec![Some(e.member)],
            Self::ClaimPassed(e) => vec![Some(e.member)],
            Self::HookReported(e) => vec![Some(e.member)],
            Self::FeedbackGiven(e) => vec![Some(e.member)],
            Self::WorktreeTaken(e) => vec![Some(e.member)],
            Self::WorktreeReleased(e) => vec![Some(e.member), e.by],
            Self::RunMoved(e) => vec![Some(e.member)],
            Self::ItemChanged(e) => vec![Some(e.by)],
            Self::ItemMoved(e) => vec![Some(e.by)],
            Self::HoldSet(e) => vec![Some(e.by)],
            Self::HoldLifted(e) => vec![e.by],
            Self::NoteAdded(e) => vec![Some(e.by)],
            Self::NoteChanged(e) | Self::NoteRemoved(e) => vec![Some(e.by)],
            Self::NoteReacted(e) => vec![Some(e.by)],
            Self::FileAttached(e) | Self::FileRemoved(e) => vec![Some(e.by)],
            Self::Linked(e) => vec![Some(e.by)],
            Self::Unlinked(e) => vec![Some(e.by)],
            Self::ItemDropped(e) => vec![Some(e.by)],
            Self::StageChanged(e) => vec![Some(e.by)],
            Self::EvidenceGiven(e) => vec![Some(e.by)],
            Self::QaTold(e) => vec![Some(e.by)],
            Self::ItemPublished(_) => Vec::new(),
        };
        named.into_iter().flatten().collect()
    }

    /// The message the event announces, for the kind that announces one.
    pub const fn message(&self) -> Option<MessageId> {
        match self {
            Self::MessagePosted(e) => Some(e.message),
            Self::ItemCreated(_)
            | Self::Claimed(_)
            | Self::Renewed(_)
            | Self::TakenOver(_)
            | Self::Released(_)
            | Self::Completed(_)
            | Self::ItemReopened(_)
            | Self::ForceReleased(_)
            | Self::ReleasedStale(_)
            | Self::AreasReturned(_)
            | Self::AreasHandedOn(_)
            | Self::Reserved(_)
            | Self::Granted(_)
            | Self::GrantRevoked(_)
            | Self::ThreadStarted(_)
            | Self::SettingsChanged(_)
            | Self::LabelChanged(_)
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
            | Self::CompletedByMerge(_)
            | Self::CompletedByClose(_)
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
            | Self::ItemPublished(_) => None,
        }
    }

    /// The conversation the event is about, for the kinds that are about one: an escalation of a
    /// conversation is about it too. A deleted conversation's event is about none, since there is
    /// nothing left to read.
    pub const fn thread(&self) -> Option<ThreadId> {
        match self {
            Self::ThreadStarted(e) => Some(e.thread),
            Self::MessagePosted(e) => Some(e.thread),
            Self::Acked(e) => Some(e.thread),
            Self::Escalated(Escalated {
                subject: EscalationSubject::Thread(thread),
                ..
            }) => Some(*thread),
            Self::Escalated(_)
            | Self::MemberRemoved(_)
            | Self::ProjectChanged(_)
            | Self::MemberRoleChanged(_)
            | Self::MemberJoined(_)
            | Self::InvitationMade(_)
            | Self::InvitationWithdrawn(_)
            | Self::ProjectEnding(_)
            | Self::ProjectKept(_)
            | Self::Pruned(_)
            | Self::ThreadDeleted(_) => None,
            Self::ItemCreated(_)
            | Self::Claimed(_)
            | Self::Renewed(_)
            | Self::TakenOver(_)
            | Self::Released(_)
            | Self::Completed(_)
            | Self::ItemReopened(_)
            | Self::ForceReleased(_)
            | Self::ReleasedStale(_)
            | Self::AreasReturned(_)
            | Self::AreasHandedOn(_)
            | Self::Reserved(_)
            | Self::Granted(_)
            | Self::GrantRevoked(_)
            | Self::SettingsChanged(_)
            | Self::LabelChanged(_)
            | Self::ItemUpdated(_)
            | Self::DependencyAdded(_)
            | Self::DependencyRemoved(_)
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
            | Self::ReviewStarted(_)
            | Self::PrMerged(_)
            | Self::PrClosed(_)
            | Self::PrDropped(_)
            | Self::ReviewEnded(_)
            | Self::CompletedByMerge(_)
            | Self::CompletedByClose(_)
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
            | Self::ItemPublished(_) => None,
        }
    }

    /// The slot the event is about, for the kinds that are about one.
    pub const fn slot(&self) -> Option<&SlotName> {
        match self {
            Self::SlotTaken(SlotTaken { slot, .. })
            | Self::SlotQueued(SlotQueued { slot, .. })
            | Self::SlotReleased(SlotReleased { slot, .. })
            | Self::SlotForceReleased(SlotForceReleased { slot, .. })
            | Self::SlotStallTakenOver(SlotStallTakenOver { slot, .. })
            | Self::SlotRenewed(SlotMember { slot, .. })
            | Self::SlotLeft(SlotMember { slot, .. })
            | Self::SlotOffered(SlotMember { slot, .. })
            | Self::SlotOfferLapsed(SlotMember { slot, .. })
            | Self::SlotExpired(SlotMember { slot, .. })
            | Self::SlotStalled(SlotMember { slot, .. })
            | Self::SlotResumed(SlotMember { slot, .. }) => Some(slot),
            Self::ItemCreated(_)
            | Self::Claimed(_)
            | Self::Renewed(_)
            | Self::TakenOver(_)
            | Self::Released(_)
            | Self::Completed(_)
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
            | Self::CompletedByMerge(_)
            | Self::CompletedByClose(_)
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

    /// The member an event is kept between: only they and the project's admins see it. `None`
    /// for an event every reader of the log may see.
    pub const fn private_to(&self) -> Option<MemberId> {
        match self {
            Self::HookReported(e) => Some(e.member),
            Self::FeedbackGiven(e) => Some(e.member),
            Self::WorktreeTaken(_)
            | Self::WorktreeReleased(_)
            | Self::RunMoved(_)
            | Self::ItemCreated(_)
            | Self::Claimed(_)
            | Self::Renewed(_)
            | Self::TakenOver(_)
            | Self::Released(_)
            | Self::Completed(_)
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
            | Self::LabelChanged(_)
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
            | Self::CompletedByMerge(_)
            | Self::CompletedByClose(_)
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
            | Self::PrStateReported(_)
            | Self::PrHeadChanged(_)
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
            | Self::ItemPublished(_) => None,
        }
    }
}

/// A work item was created.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemCreated {
    /// Its local id.
    pub item: ItemId,
    /// Its reference in an outside tracker, when it has one.
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// Who created it.
    pub by: MemberId,
    /// Why an admin created it without asking about the open items similar to it; `None` when
    /// they were asked about, or when the creation asks about none. A creation stored before
    /// creations could skip the question reads as one that asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub similar_unchecked: Option<ChangeReason>,
    /// The item it was created as a part of. A creation stored before items had parts reads as one
    /// of an item on its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ItemId>,
}

/// A member claimed a free item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claimed {
    /// The item.
    pub item: ItemId,
    /// The member now holding it.
    pub member: MemberId,
    /// The session that claimed it.
    pub session: SessionId,
    /// That session's host.
    pub host: HostName,
    /// The areas the claim declares.
    pub areas: BTreeSet<QualifiedArea>,
}

/// A member claimed an item they already held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Renewed {
    /// The item.
    pub item: ItemId,
    /// The member holding it.
    pub member: MemberId,
    /// The session that renewed it.
    pub session: SessionId,
    /// That session's host.
    pub host: HostName,
    /// The areas the claim declares after the renewal.
    pub areas: BTreeSet<QualifiedArea>,
}

/// A member took over another member's stale claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakenOver {
    /// The item.
    pub item: ItemId,
    /// The member now holding it.
    pub member: MemberId,
    /// The member whose stale claim ended.
    pub previous: MemberId,
    /// The session that took it.
    pub session: SessionId,
    /// That session's host.
    pub host: HostName,
    /// The areas the new claim declares.
    pub areas: BTreeSet<QualifiedArea>,
}

/// The holder released their claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Released {
    /// The item.
    pub item: ItemId,
    /// The member who held it.
    pub member: MemberId,
}

/// The holder completed their claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Completed {
    /// The item.
    pub item: ItemId,
    /// The member who held it.
    pub member: MemberId,
}

/// A completed item was claimed again, because the tracker it is imported from still had it open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemReopened {
    /// The item.
    pub item: ItemId,
    /// The member whose claim brought it back.
    pub by: MemberId,
}

/// An admin ended a claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForceReleased {
    /// The item.
    pub item: ItemId,
    /// The member who held it.
    pub member: MemberId,
    /// The admin; `None` when the service's operator did it from the server's command line.
    pub by: Option<MemberId>,
}

/// The server released a working claim whose work stopped showing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleasedStale {
    /// The item.
    pub item: ItemId,
    /// The member who held it.
    pub member: MemberId,
    /// The claim's last sign of its own work, written in RFC 3339.
    #[serde(with = "time::serde::rfc3339")]
    pub last_seen: OffsetDateTime,
}

/// The server gave back areas of a live claim nothing of its work showed in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AreasReturned {
    /// The item of the claim.
    pub item: ItemId,
    /// Its holder.
    pub member: MemberId,
    /// The areas it holds no more.
    pub areas: BTreeSet<QualifiedArea>,
}

/// A claim gave its areas up when its item's tracker moved the item into a state at which areas
/// are freed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AreasHandedOn {
    /// The item of the claim.
    pub item: ItemId,
    /// Its holder.
    pub member: MemberId,
    /// The areas it gave up: those it held and those it waited for.
    pub areas: BTreeSet<QualifiedArea>,
    /// The tracker state the item moved to.
    pub state: SourceStatus,
}

/// A claim gained areas or shared paths through an edit check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reserved {
    /// The item of the claim.
    pub item: ItemId,
    /// Its member.
    pub member: MemberId,
    /// The areas added.
    pub areas: BTreeSet<QualifiedArea>,
    /// The paths recorded as shared.
    pub paths: BTreeSet<RepoPath>,
}

/// A holder granted another member edits in an area, or yw granted them on the holder's behalf.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Granted {
    /// The stored grant.
    pub grant: GrantId,
    /// The grantee's work item.
    pub item: ItemId,
    /// The area.
    pub area: QualifiedArea,
    /// The holder whose grant it is.
    pub from: MemberId,
    /// The member who may edit.
    pub to: MemberId,
    /// Who decided: the holder, or yw with its reason. An event stored without one was the
    /// holder's.
    #[serde(default)]
    pub decided: GrantDecision,
    /// When the request the grant answers was asked, written in RFC 3339: the oldest of the request
    /// that prompted it and those it settled, whoever decided. `None` for a
    /// grant no request asked for, and for an event stored before the time was kept; left out of
    /// the payload when `None`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub asked_at: Option<OffsetDateTime>,
}

/// Why a grant ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GrantEnd {
    /// The grantor revoked it.
    Revoked,
    /// The grantor no longer holds the area through a live claim.
    GrantorLeft,
    /// The grantee's claim on the item ended.
    GranteeLeft,
}

/// A grant ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantRevoked {
    /// The grant that ended.
    pub grant: GrantId,
    /// The grantee's work item.
    pub item: ItemId,
    /// The area.
    pub area: QualifiedArea,
    /// The holder who had granted.
    pub from: MemberId,
    /// The member who could edit.
    pub to: MemberId,
    /// Why it ended.
    pub cause: GrantEnd,
    /// The member who revoked it: its grantor or an admin. Set only when it was revoked; `None`
    /// when it ended with a claim, and for a revoke stored before who revoked was recorded.
    #[serde(default)]
    pub by: Option<MemberId>,
}

/// A conversation started. Carries no subject.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadStarted {
    /// The thread.
    pub thread: ThreadId,
    /// Who started it; `None` for yw.
    pub author: Option<MemberId>,
    /// The work item it is about, if any.
    pub item: Option<ItemId>,
}

/// A message was posted. Carries no body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessagePosted {
    /// The thread.
    pub thread: ThreadId,
    /// The message.
    pub message: MessageId,
    /// Who wrote it; `None` for yw.
    pub author: Option<MemberId>,
}

/// The project's settings changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsChanged {
    /// Who changed them.
    pub by: MemberId,
}

/// A work item's facts changed. Carries the ids only; the item is read for what it says now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemUpdated {
    /// The item.
    pub item: ItemId,
    /// Who changed it, or with whose token yw read the change in the tracker.
    pub by: MemberId,
    /// Whether yw read the change in the tracker, so that no member made it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_tracker: bool,
}

/// A work item became blocked by another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyAdded {
    /// The item that waits.
    pub item: ItemId,
    /// The item it waits for.
    pub blocked_by: ItemId,
    /// Who recorded it.
    pub by: MemberId,
}

/// A work item stopped being blocked by another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyRemoved {
    /// The item that waited.
    pub item: ItemId,
    /// The item it waited for.
    pub blocked_by: ItemId,
    /// Who removed it.
    pub by: MemberId,
}

/// A claim became wide, or its wide scope grew. Carries no reason; the claim is read for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WideClaimed {
    /// The item of the claim.
    pub item: ItemId,
    /// Its member.
    pub member: MemberId,
    /// Every area the wide scope names now.
    pub areas: BTreeSet<QualifiedArea>,
}

/// An acknowledgement of a wide claim's announcement, by its holder or by yw on the holder's
/// behalf, granted edits in one area.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WideGrantedByAck {
    /// The stored grant; it ends like any grant, with a `grant_revoked` naming it.
    pub grant: GrantId,
    /// The wide claim's item.
    pub item: ItemId,
    /// The area.
    pub area: QualifiedArea,
    /// The holder asked, whose grant it is.
    pub by: MemberId,
    /// The wide claim's member, who may edit.
    pub to: MemberId,
    /// Who acknowledged: the holder, or yw with its reason. An event stored without one was the
    /// holder's.
    #[serde(default)]
    pub decided: GrantDecision,
}

/// A recipient acknowledged a message. Carries the ids and the member only, like the message
/// events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acked {
    /// The thread of the message.
    pub thread: ThreadId,
    /// The message.
    pub message: MessageId,
    /// The recipient who acknowledged it.
    pub by: MemberId,
}

/// A slot event that names the slot and one member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotMember {
    /// The slot.
    pub slot: SlotName,
    /// The member.
    pub member: MemberId,
}

/// A member took a slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotTaken {
    /// The slot.
    pub slot: SlotName,
    /// The member now holding it.
    pub member: MemberId,
    /// Why, as every member reads it.
    pub purpose: Purpose,
}

/// A member joined a queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotQueued {
    /// The slot asked for.
    pub slot: SlotName,
    /// The member waiting.
    pub member: MemberId,
    /// Why they want it.
    pub purpose: Purpose,
}

/// The holder released a slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotReleased {
    /// The slot.
    pub slot: SlotName,
    /// The member who held it.
    pub member: MemberId,
    /// How the run held under it ended, when a run released it.
    pub exit: Option<RunExit>,
}

/// Why a hold, a place or an offer was ended by someone other than its member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForceCause {
    /// An admin ended the hold, giving the holder a reason.
    Admin,
    /// The settings no longer declare the slot.
    SlotRemoved,
    /// The member was removed from the project.
    MemberRemoved,
}

/// A hold, a place in a queue or an offer was ended by someone other than its member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotForceReleased {
    /// The slot.
    pub slot: SlotName,
    /// The member who held it, waited for it or was offered it.
    pub member: MemberId,
    /// The admin who ended it; `None` when the service's operator did it from the server's
    /// command line.
    pub by: Option<MemberId>,
    /// Why.
    pub cause: ForceCause,
}

/// A member took over another member's stalled hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotStallTakenOver {
    /// The slot.
    pub slot: SlotName,
    /// The member now holding it.
    pub member: MemberId,
    /// The member whose hold stalled.
    pub previous: MemberId,
    /// Why the new member holds it.
    pub purpose: Purpose,
}

/// The project's arbiters were asked to settle something: by a member, by yw for a member, or by
/// yw on its own. Carries no reason; the conversation it started holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Escalated {
    /// What it is about.
    pub subject: EscalationSubject,
    /// The member who escalated; for one yw raised on its own, the member it is recorded for, one
    /// of its parties, who asked nothing.
    pub by: MemberId,
    /// Whether yw raised it on its own, nobody having asked. An event stored without it was asked
    /// for.
    #[serde(default)]
    pub by_dibs: bool,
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

/// A claim's holder recorded a pull request on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewStarted {
    /// The item.
    pub item: ItemId,
    /// The member holding it.
    pub member: MemberId,
    /// Every pull request the claim records now.
    pub prs: BTreeSet<PrRef>,
}

/// The merge of a pull request a claim recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrMerged {
    /// The item of the claim.
    pub item: ItemId,
    /// The member holding it.
    pub member: MemberId,
    /// The pull request.
    pub pr: PrRef,
    /// Whether the merge delivered the work: a merge into a branch of another pull request does not.
    /// `None` in an event of before events said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivered: Option<bool>,
}

/// A pull request a claim recorded, closed without a merge or taken back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrReported {
    /// The item of the claim.
    pub item: ItemId,
    /// The member holding it.
    pub member: MemberId,
    /// The pull request.
    pub pr: PrRef,
}

/// A claim's review ended and its holder works on it again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewEnded {
    /// The item.
    pub item: ItemId,
    /// The member holding it.
    pub member: MemberId,
    /// Who ended it by taking its last pull request back; `None` when that one was closed or merged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<MemberId>,
}

/// A merge completed a claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletedByMerge {
    /// The item.
    pub item: ItemId,
    /// The member who held it.
    pub member: MemberId,
}

/// The tracker closed a claim's item, and the server completed the claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletedByClose {
    /// The item.
    pub item: ItemId,
    /// The member who held it.
    pub member: MemberId,
}

/// A claim's work was seen on a branch it did not record for the repository before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchRecorded {
    /// The item of the claim.
    pub item: ItemId,
    /// Its holder.
    pub member: MemberId,
    /// The repository.
    pub repo: RepoId,
    /// The branch the claim records there now.
    pub branch: BranchName,
    /// Where the branch was learned from; an event stored without one was learned from a
    /// checkout.
    #[serde(default)]
    pub source: BranchSourceKind,
}

/// What a claim's branch changes was reported anew. Carries how many paths, never the paths: a
/// footprint is read for them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FootprintChanged {
    /// The item of the claim.
    pub item: ItemId,
    /// Its holder.
    pub member: MemberId,
    /// The repository.
    pub repo: RepoId,
    /// The branch.
    pub branch: BranchName,
    /// How many paths the branch changes, as reported.
    pub paths: usize,
    /// Whether the report holds fewer paths than the branch changes.
    pub truncated: bool,
}

/// The radar found an overlap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlapFound {
    /// Its kind.
    pub kind: OverlapKind,
    /// The items it names.
    pub items: BTreeSet<ItemId>,
    /// The merged pull request, for a moved base.
    pub pr: Option<PrRef>,
    /// The paths it is on, the first [`OverlapFound::MAX_PATHS`] in order.
    pub paths: BTreeSet<RepoPath>,
}

impl OverlapFound {
    /// The most paths the event carries.
    pub const MAX_PATHS: usize = 100;
}

/// yw stored an order for a collision. Serialised flat: `kind`, `items`, `first` (the item that
/// lands first, `null` for a tie), `rule` (the code of the rule that decided, or `tied`) and
/// `changed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlapOrdered {
    /// The collision's kind: `same_file` or `contract`.
    pub kind: OverlapKind,
    /// Its two items, in the stored overlap's order.
    pub items: BTreeSet<ItemId>,
    /// Which item lands first and why, or a tie.
    #[serde(flatten)]
    pub order: OverlapOrder,
    /// Whether it replaced an order stored before; `false` for the first order of a collision.
    pub changed: bool,
}

impl OverlapOrdered {
    /// The event for the order `overlap` carries; `None` for an overlap without one, which is a
    /// moved base or a collision whose order was not worked out.
    pub fn of(overlap: &Overlap, changed: bool) -> Option<Self> {
        overlap.order().map(|order| Self {
            kind: overlap.kind(),
            items: overlap.items().clone(),
            order: *order,
            changed,
        })
    }
}

/// An area on its way from a debt claim to a feature claim. Carries the area and the two items;
/// the claims are read for their holders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AreaPassing {
    /// The area.
    pub area: QualifiedArea,
    /// The item of the debt claim that holds it, or held it.
    pub from: ItemId,
    /// The item of the feature claim that waits for it, or holds it now.
    pub to: ItemId,
}

/// A claim's holder gave areas of it up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimNarrowed {
    /// The item of the claim.
    pub item: ItemId,
    /// Its holder.
    pub member: MemberId,
    /// The areas it no longer holds or waits for.
    pub areas: BTreeSet<QualifiedArea>,
}

/// Whose a claim became when it passed between a member and a run of theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimOwner {
    /// The run's.
    Run,
    /// The member's own again.
    Member,
}

/// A claim passed to a run of its member, or back from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimPassed {
    /// The item of the claim.
    pub item: ItemId,
    /// The member who holds it all along.
    pub member: MemberId,
    /// The run that took the claim on, or gave it back.
    pub run: RunKey,
    /// Whose it is now.
    pub to: ClaimOwner,
}

/// A claim stopped waiting for an area it was not handed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitWithdrawn {
    /// The area.
    pub area: QualifiedArea,
    /// The item of the debt claim it waited for.
    pub from: ItemId,
    /// The item of the claim that waited.
    pub to: ItemId,
    /// Why it stopped waiting.
    pub reason: WithdrawReason,
}

/// Why a request to hand an area over could not be escalated. Serialised as `no_arbiters`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnescalatedReason {
    /// The project names no arbiter, other than the member it would be sent for, who is a person
    /// of the project.
    NoArbiters,
}

/// A request to hand an area over that could not be escalated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YieldUnescalated {
    /// The area.
    pub area: QualifiedArea,
    /// The item of the debt claim that holds it.
    pub from: ItemId,
    /// The item of the claim that waits for it.
    pub to: ItemId,
    /// Why.
    pub reason: UnescalatedReason,
}

/// A member's machine reported what it counted on a day: refusals and failures by kind, and how
/// long hooks took. Never a path, a command line or a work item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookReported {
    /// The member.
    pub member: MemberId,
    /// Their machine.
    pub host: HostName,
    /// The day, in UTC.
    pub day: ReportDay,
    /// What was counted.
    #[serde(flatten)]
    pub counts: DayCounts,
}

/// A member's agent gave feedback on the guard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackGiven {
    /// The member.
    pub member: MemberId,
    /// What it is about.
    pub about: Feedback,
    /// Why, as the member wrote it.
    pub reason: FeedbackReason,
}

/// An integration reported whether a pull request merges cleanly into its base, and that differs
/// from what it reported last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrStateReported {
    /// The pull request.
    pub pr: PrRef,
    /// Whether it merges without a conflict.
    pub mergeable: bool,
}

/// The tracker answered a last commit of a pull request that is not the one known before, or that a
/// pull request known as closed is not closed any more. It is told of the pull requests of the items,
/// held or done, that are open or merged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrHeadChanged {
    /// The pull request.
    pub pr: PrRef,
    /// The commit it is at.
    pub head: CommitSha,
}

/// A worktree of a member's pool was taken. Every member of the project sees it, as every member's
/// board shows the hold; so it carries only what the board shows of the hold — never the machine,
/// the pool, the session or the agent, which stay on the member's machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeTaken {
    /// The member whose pool it is.
    pub member: MemberId,
    /// The host of the session that took it.
    pub host: HostName,
    /// The worktree.
    pub worktree: WorktreeName,
    /// Whether a session or one of its agents holds it.
    pub holder: HolderKind,
    /// Why.
    pub purpose: Purpose,
}

/// Why a worktree hold ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeReleaseCause {
    /// Its member, or an admin, released it.
    Released,
    /// Its holder went unseen for longer than its kind of holder may.
    Silent,
    /// The session holding it, or whose agent held it, ended.
    SessionEnded,
    /// The member was removed from the project.
    MemberRemoved,
}

/// A worktree hold ended. Carries what [`WorktreeTaken`] carries, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeReleased {
    /// The member whose pool it is.
    pub member: MemberId,
    /// The host of the session that held it.
    pub host: HostName,
    /// The worktree.
    pub worktree: WorktreeName,
    /// Whether a session or one of its agents held it.
    pub holder: HolderKind,
    /// Why it was held.
    pub purpose: Purpose,
    /// Why it ended.
    pub cause: WorktreeReleaseCause,
    /// The admin who ended another member's hold or removed the member; `None` when the member
    /// released it, when it ended on its own, or when the service's operator acted from the
    /// server's command line.
    pub by: Option<MemberId>,
}

/// A managed run stands elsewhere than it was last reported, tells every member another story of
/// its change, got the pictures of its story, changed another number of files or lines, waits for
/// the member who runs it for another reason, or tells them something new of its sessions, of its
/// turns or of how its pull request went apart from it. Carries where it stands, and never why it
/// stopped. It is no part of the history of the items it names: a run moves many times, and what it
/// does to an item is told by the item's own events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunMoved {
    /// The run.
    pub run: RunKey,
    /// The member who runs it.
    pub member: MemberId,
    /// What it works on, the item it was started for first.
    pub items: Vec<ItemId>,
    /// Its state.
    pub state: RunState,
    /// Whether something other than the work stopped it.
    pub held_up: bool,
}

impl RunMoved {
    /// Where `run` stands now.
    pub fn of(run: &KeptRun) -> Self {
        let report = &run.report;
        Self {
            run: run.run.clone(),
            member: run.member,
            items: report.items.all().iter().map(|item| item.item).collect(),
            state: report.standing.state,
            held_up: report.standing.held_up,
        }
    }
}

/// An admin deleted a conversation. Carries the id only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadDeleted {
    /// The conversation.
    pub thread: ThreadId,
    /// The admin; `None` when the service's operator did it from the server's command line.
    pub by: Option<MemberId>,
}

/// An item's fields changed. Carries each changed field's value before and after, so the history
/// reads without the item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemChanged {
    /// The item.
    pub item: ItemId,
    /// Who changed it.
    pub by: MemberId,
    /// Why.
    pub reason: ChangeReason,
    /// Each changed field, in a fixed field order.
    pub changes: Vec<FieldChange>,
}

/// An item moved in the queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemMoved {
    /// The item.
    pub item: ItemId,
    /// Who moved it.
    pub by: MemberId,
    /// Why.
    pub reason: ChangeReason,
    /// Its rank before.
    pub before: Rank,
    /// Its rank after.
    pub after: Rank,
}

/// A member held an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldSet {
    /// The item held.
    pub item: ItemId,
    /// The hold.
    pub hold: HoldId,
    /// What it waits for.
    pub kind: HoldKind,
    /// What it says.
    pub text: HoldText,
    /// Who set it.
    pub by: MemberId,
}

/// A hold on an item was lifted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldLifted {
    /// The item.
    pub item: ItemId,
    /// The hold.
    pub hold: HoldId,
    /// The member who lifted it; `None` when a fact met it.
    pub by: Option<MemberId>,
    /// Why: the member's reason, or the fact.
    pub reason: LiftReason,
}

/// A note was written on an item. Carries the ids only; the note is read for its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteAdded {
    /// The item.
    pub item: ItemId,
    /// The note.
    pub note: NoteId,
    /// Its author.
    pub by: MemberId,
    /// Whether it is also posted on the item's issue in the tracker.
    pub publish: bool,
    /// Whether its author only read it in the tracker, where someone who is no member wrote it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_tracker: bool,
}

/// A note and its author, who changed or deleted it. Carries the ids only: the note is read for
/// what it says now, and what it said before is kept nowhere.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthoredNote {
    /// The item.
    pub item: ItemId,
    /// The note.
    pub note: NoteId,
    /// Its author.
    pub by: MemberId,
}

/// A member reacted to a note, or took a reaction back. It is no part of the item's history: open
/// pages read the note again by it, and it is pruned with the rest of the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteReacted {
    /// The item the note is on.
    pub item: ItemId,
    /// The note.
    pub note: NoteId,
    /// Who reacted.
    pub by: MemberId,
    /// The reaction.
    pub reaction: Reaction,
    /// Whether it was given rather than taken back.
    pub given: bool,
}

/// A file of an item or of a note on it, and the member who attached or removed it. It is named
/// here as well, for whoever reads the history when the file is gone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandledFile {
    /// The item.
    pub item: ItemId,
    /// The file.
    pub file: FileId,
    /// Who attached or removed it.
    pub by: MemberId,
    /// What it is called.
    pub name: FileName,
}

/// A member linked one item to another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Linked {
    /// The item the link was recorded on.
    pub from: ItemId,
    /// The item it points to.
    pub to: ItemId,
    /// How they relate.
    pub kind: LinkKind,
    /// Who linked them.
    pub by: MemberId,
}

/// A member took a link between two items back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unlinked {
    /// The item the link was recorded on.
    pub from: ItemId,
    /// The item it pointed to.
    pub to: ItemId,
    /// How it related them.
    pub kind: LinkKind,
    /// Who took it back.
    pub by: MemberId,
    /// Why.
    pub reason: ChangeReason,
}

/// An item was dropped: by a member with a reason, or into the older item it is the same work
/// as.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemDropped {
    /// The item dropped.
    pub item: ItemId,
    /// Who dropped it.
    pub by: MemberId,
    /// The item it is the same work as, for a drop by a `same` link.
    pub into: Option<ItemId>,
    /// The member's reason, for a drop asked for on its own.
    pub reason: Option<DropReason>,
}

/// A claimed item's stage was moved: by a member, or to where the tracker's board shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageChanged {
    /// The item.
    pub item: ItemId,
    /// Who moved it, or with whose token yw read the board.
    pub by: MemberId,
    /// Why.
    pub reason: ChangeReason,
    /// The stage it was at.
    pub from: Stage,
    /// The stage it is at now.
    pub to: Stage,
    /// Whether yw took the stage from the tracker's board, so that no member moved it here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_tracker: bool,
}

/// Evidence was given on an item. Carries its digest; the evidence is read for its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceGiven {
    /// The item.
    pub item: ItemId,
    /// Who gave it.
    pub by: MemberId,
    /// The digest the evidence is known by.
    pub digest: EvidenceDigest,
    /// Automated checks recorded by a local run carry no tracker close authorization.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub run_checks: bool,
}

/// A member told what a check of an item's work came to. One event says all of it, the hold it put
/// on the item for a person and the one of the outcome before it that it lifted included.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QaTold {
    /// The item.
    pub item: ItemId,
    /// Who told it.
    pub by: MemberId,
    /// What the check came to.
    pub result: QaResult,
    /// The commit that was checked, when it was said.
    pub commit: Option<CommitSha>,
    /// What the check found.
    pub summary: QaSummary,
    /// What a person has to decide, when somebody does.
    pub needs_person: Option<HoldText>,
    /// The hold that was put on the item for it.
    pub hold: Option<HoldId>,
    /// The hold of the outcome before, which ended with it.
    pub lifted: Option<HoldId>,
}

/// A label of the project was made, renamed, recoloured or deleted. An item's own history says when
/// one was put on it or taken off by hand; what becomes of the label itself is said here alone, for all
/// the items that have it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelChanged {
    /// Who did it.
    pub by: MemberId,
    /// The label, by the name it has since; one that was deleted, by the name it had.
    pub label: LabelName,
    /// What became of it.
    pub change: LabelChange,
}

/// An item got an issue in the tracker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemPublished {
    /// The item.
    pub item: ItemId,
    /// The issue.
    pub reference: ExternalRef,
}

mod people;
mod words;

pub use people::{
    InvitationMade, InvitationWithdrawn, MemberJoined, MemberRoleChanged, ProjectChanged,
    ProjectEnding, ProjectKept,
};

#[cfg(test)]
mod created_tests;
#[cfg(test)]
mod history_tests;
#[cfg(test)]
pub(crate) mod samples;
#[cfg(test)]
mod words_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::radar::OrderRule;
    use crate::testing::{ALICE, BOB, area};

    fn every_kind() -> Vec<EventKind> {
        let item = ItemId(4);
        let host = HostName::parse("laptop").unwrap();
        let areas = BTreeSet::from([area("api:billing"), area("web:checkout")]);
        vec![
            EventKind::ItemCreated(ItemCreated {
                item,
                external_ref: Some(ExternalRef::parse("gh:acme/web#12").unwrap()),
                title: Title::parse("Rounding in invoices").unwrap(),
                by: ALICE,
                similar_unchecked: None,
                parent: Some(ItemId(3)),
            }),
            EventKind::Claimed(Claimed {
                item,
                member: ALICE,
                session: SessionId(1),
                host: host.clone(),
                areas: areas.clone(),
            }),
            EventKind::Renewed(Renewed {
                item,
                member: ALICE,
                session: SessionId(2),
                host: host.clone(),
                areas: areas.clone(),
            }),
            EventKind::TakenOver(TakenOver {
                item,
                member: BOB,
                previous: ALICE,
                session: SessionId(3),
                host,
                areas,
            }),
            EventKind::Released(Released { item, member: BOB }),
            EventKind::Completed(Completed { item, member: BOB }),
            EventKind::ForceReleased(ForceReleased {
                item,
                member: BOB,
                by: Some(ALICE),
            }),
            EventKind::Reserved(Reserved {
                item,
                member: BOB,
                areas: BTreeSet::from([area("api:search")]),
                paths: BTreeSet::from([RepoPath::parse("api:config/app.yaml").unwrap()]),
            }),
            EventKind::Granted(Granted {
                grant: GrantId(1),
                item,
                area: area("api:billing"),
                from: ALICE,
                to: BOB,
                decided: GrantDecision::Holder,
                asked_at: None,
            }),
            EventKind::GrantRevoked(GrantRevoked {
                grant: GrantId(1),
                item,
                area: area("api:billing"),
                from: ALICE,
                to: BOB,
                cause: GrantEnd::GranteeLeft,
                by: None,
            }),
            EventKind::ThreadStarted(ThreadStarted {
                thread: ThreadId(5),
                author: Some(ALICE),
                item: Some(item),
            }),
            EventKind::MessagePosted(MessagePosted {
                thread: ThreadId(5),
                message: MessageId(6),
                author: Some(ALICE),
            }),
            EventKind::SettingsChanged(SettingsChanged { by: ALICE }),
            EventKind::ItemUpdated(ItemUpdated {
                item,
                by: BOB,
                from_tracker: false,
            }),
            EventKind::DependencyAdded(DependencyAdded {
                item,
                blocked_by: ItemId(5),
                by: BOB,
            }),
            EventKind::DependencyRemoved(DependencyRemoved {
                item,
                blocked_by: ItemId(5),
                by: ALICE,
            }),
            EventKind::Acked(Acked {
                thread: ThreadId(5),
                message: MessageId(6),
                by: BOB,
            }),
            EventKind::WideClaimed(WideClaimed {
                item,
                member: ALICE,
                areas: BTreeSet::from([area("api:billing"), area("web:checkout")]),
            }),
            EventKind::WideGrantedByAck(WideGrantedByAck {
                grant: GrantId(2),
                item,
                area: area("api:billing"),
                by: BOB,
                to: ALICE,
                decided: GrantDecision::Untouched,
            }),
            EventKind::Escalated(Escalated {
                subject: EscalationSubject::Item(item),
                by: BOB,
                by_dibs: false,
            }),
            EventKind::Escalated(Escalated {
                subject: EscalationSubject::Thread(ThreadId(5)),
                by: ALICE,
                by_dibs: true,
            }),
            EventKind::MemberRemoved(MemberRemoved {
                member: BOB,
                by: Some(ALICE),
            }),
            EventKind::Pruned(Pruned {
                counts: PruneCounts {
                    threads: 2,
                    messages: 5,
                    events: 40,
                    ..PruneCounts::default()
                },
            }),
            EventKind::ThreadDeleted(ThreadDeleted {
                thread: ThreadId(5),
                by: None,
            }),
            EventKind::ThreadStarted(ThreadStarted {
                thread: ThreadId(8),
                author: None,
                item: None,
            }),
            EventKind::ItemReopened(ItemReopened { item, by: ALICE }),
        ]
    }

    fn slot_kinds() -> Vec<EventKind> {
        let slot = SlotName::parse("deploy:prod").unwrap();
        let purpose = Purpose::parse("ship 2.4").unwrap();
        let one = || SlotMember {
            slot: slot.clone(),
            member: ALICE,
        };
        vec![
            EventKind::SlotTaken(SlotTaken {
                slot: slot.clone(),
                member: ALICE,
                purpose: purpose.clone(),
            }),
            EventKind::SlotRenewed(one()),
            EventKind::SlotQueued(SlotQueued {
                slot: slot.clone(),
                member: ALICE,
                purpose: purpose.clone(),
            }),
            EventKind::SlotLeft(one()),
            EventKind::SlotOffered(one()),
            EventKind::SlotOfferLapsed(one()),
            EventKind::SlotReleased(SlotReleased {
                slot: slot.clone(),
                member: ALICE,
                exit: Some(RunExit::Code(3)),
            }),
            EventKind::SlotExpired(one()),
            EventKind::SlotForceReleased(SlotForceReleased {
                slot: slot.clone(),
                member: ALICE,
                by: Some(BOB),
                cause: ForceCause::SlotRemoved,
            }),
            EventKind::SlotStalled(one()),
            EventKind::SlotResumed(one()),
            EventKind::SlotStallTakenOver(SlotStallTakenOver {
                slot,
                member: BOB,
                previous: ALICE,
                purpose,
            }),
        ]
    }

    #[test]
    fn slot_events_round_trip_and_carry_the_slot_its_members_and_purpose_only() {
        let allowed = [
            "slot", "member", "purpose", "exit", "by", "cause", "previous",
        ];
        for kind in slot_kinds() {
            let value = serde_json::to_value(&kind).unwrap();
            assert_eq!(value["kind"], kind.name());
            assert!(kind.name().starts_with("slot_"));
            assert_eq!(value["payload"]["slot"], "deploy:prod");
            for field in value["payload"].as_object().unwrap().keys() {
                assert!(
                    allowed.contains(&field.as_str()),
                    "{} carries {field}",
                    kind.name()
                );
            }
            assert_eq!(kind.slot().map(SlotName::as_str), Some("deploy:prod"));
            assert_eq!((kind.message(), kind.thread()), (None, None));
            let back: EventKind = serde_json::from_value(value).unwrap();
            assert_eq!(back, kind);
        }
        let members: Vec<BTreeSet<MemberId>> =
            slot_kinds().iter().map(EventKind::members).collect();
        assert_eq!(members[8], BTreeSet::from([ALICE, BOB]));
        assert_eq!(members[11], BTreeSet::from([ALICE, BOB]));
        assert!(
            members[..8]
                .iter()
                .all(|named| *named == BTreeSet::from([ALICE]))
        );
        let released = serde_json::to_value(&slot_kinds()[6]).unwrap();
        assert_eq!(released["payload"]["exit"], serde_json::json!({"code": 3}));
        assert_eq!(every_kind()[0].slot(), None);
    }

    fn review_kinds() -> Vec<EventKind> {
        let item = ItemId(4);
        let pr = PrRef::parse("acme/api#12").unwrap();
        vec![
            EventKind::ReviewStarted(ReviewStarted {
                item,
                member: ALICE,
                prs: BTreeSet::from([pr.clone(), PrRef::parse("acme/web#3").unwrap()]),
            }),
            EventKind::PrMerged(PrMerged {
                item,
                member: ALICE,
                pr: pr.clone(),
                delivered: Some(true),
            }),
            EventKind::PrClosed(PrReported {
                item,
                member: ALICE,
                pr: pr.clone(),
            }),
            EventKind::PrDropped(PrReported {
                item,
                member: ALICE,
                pr,
            }),
            EventKind::ReviewEnded(ReviewEnded {
                item,
                member: ALICE,
                by: None,
            }),
            EventKind::CompletedByMerge(CompletedByMerge {
                item,
                member: ALICE,
            }),
            EventKind::CompletedByClose(CompletedByClose {
                item,
                member: ALICE,
            }),
        ]
    }

    #[test]
    fn review_events_round_trip_and_carry_the_item_its_holder_pull_requests_and_the_delivery_only()
    {
        let allowed = ["item", "member", "prs", "pr", "delivered"];
        for kind in review_kinds() {
            let value = serde_json::to_value(&kind).unwrap();
            assert_eq!(value["kind"], kind.name());
            assert_eq!(value["payload"]["item"], 4);
            for field in value["payload"].as_object().unwrap().keys() {
                assert!(
                    allowed.contains(&field.as_str()),
                    "{} carries {field}",
                    kind.name()
                );
            }
            assert_eq!(kind.members(), BTreeSet::from([ALICE]));
            assert_eq!(
                (kind.message(), kind.thread(), kind.slot()),
                (None, None, None)
            );
            let back: EventKind = serde_json::from_value(value).unwrap();
            assert_eq!(back, kind);
        }
        let started = serde_json::to_value(&review_kinds()[0]).unwrap();
        assert_eq!(
            started["payload"]["prs"],
            serde_json::json!(["acme/api#12", "acme/web#3"])
        );
    }

    #[test]
    fn a_merge_logged_before_events_told_of_the_delivery_is_read_as_not_saying() {
        let mut before = serde_json::to_value(&review_kinds()[1]).unwrap();
        let payload = before["payload"].as_object_mut().unwrap();
        assert_eq!(payload.remove("delivered"), Some(serde_json::json!(true)));
        let read: EventKind = serde_json::from_value(before.clone()).unwrap();
        assert_eq!(serde_json::to_value(&read).unwrap(), before);
    }

    #[test]
    fn radar_events_round_trip_and_carry_ids_branches_counts_and_overlap_paths_only() {
        let item = ItemId(4);
        let repo = RepoId::parse("api").unwrap();
        let branch = BranchName::parse("alice/4-rates").unwrap();
        let kinds = [
            EventKind::BranchRecorded(BranchRecorded {
                item,
                member: ALICE,
                repo: repo.clone(),
                branch: branch.clone(),
                source: BranchSourceKind::Worktree,
            }),
            EventKind::FootprintChanged(FootprintChanged {
                item,
                member: ALICE,
                repo,
                branch,
                paths: 2,
                truncated: false,
            }),
            EventKind::OverlapFound(OverlapFound {
                kind: OverlapKind::SameFile,
                items: BTreeSet::from([item, ItemId(5)]),
                pr: None,
                paths: BTreeSet::from([RepoPath::parse("api:config/app.yaml").unwrap()]),
            }),
        ];
        let names: Vec<&str> = kinds.iter().map(EventKind::name).collect();
        assert_eq!(
            names,
            ["branch_recorded", "footprint_changed", "overlap_found"]
        );
        for kind in &kinds {
            let value = serde_json::to_value(kind).unwrap();
            assert_eq!(value["kind"], kind.name());
            let back: EventKind = serde_json::from_value(value).unwrap();
            assert_eq!(&back, kind);
            assert_eq!(
                (
                    kind.message(),
                    kind.thread(),
                    kind.slot(),
                    kind.completion()
                ),
                (None, None, None, None)
            );
        }
        assert_eq!(
            serde_json::to_value(&kinds[1]).unwrap()["payload"],
            serde_json::json!({"item": 4, "member": 1, "repo": "api", "branch": "alice/4-rates",
                               "paths": 2, "truncated": false})
        );
        assert_eq!(
            serde_json::to_value(&kinds[2]).unwrap()["payload"],
            serde_json::json!({"kind": "same_file", "items": [4, 5], "pr": null,
                               "paths": ["api:config/app.yaml"]})
        );
        assert_eq!(kinds[0].members(), BTreeSet::from([ALICE]));
        assert!(
            kinds[2].members().is_empty(),
            "an overlap names items, not members"
        );
    }

    #[test]
    fn a_recorded_branch_names_its_source_and_one_stored_without_a_source_was_a_checkouts() {
        let recorded = |source| {
            EventKind::BranchRecorded(BranchRecorded {
                item: ItemId(4),
                member: ALICE,
                repo: RepoId::parse("api").unwrap(),
                branch: BranchName::parse("alice/4-rates").unwrap(),
                source,
            })
        };
        for (source, name) in [
            (BranchSourceKind::PullRequest, "pull_request"),
            (BranchSourceKind::Worktree, "worktree"),
            (BranchSourceKind::Named, "named"),
            (BranchSourceKind::Checkout, "checkout"),
        ] {
            let value = serde_json::to_value(recorded(source)).unwrap();
            assert_eq!(
                value["payload"],
                serde_json::json!({"item": 4, "member": 1, "repo": "api",
                                   "branch": "alice/4-rates", "source": name})
            );
            assert_eq!(source.code(), name);
            let back: EventKind = serde_json::from_value(value).unwrap();
            assert_eq!(back, recorded(source));
        }
        let before: EventKind = serde_json::from_value(serde_json::json!({
            "kind": "branch_recorded",
            "payload": {"item": 4, "member": 1, "repo": "api", "branch": "alice/4-rates"}
        }))
        .unwrap();
        assert_eq!(before, recorded(BranchSourceKind::Checkout));
    }

    #[test]
    fn handover_events_round_trip_and_carry_areas_items_and_the_narrowing_holder_only() {
        let passing = AreaPassing {
            area: area("api:billing"),
            from: ItemId(7),
            to: ItemId(4),
        };
        let kinds = [
            EventKind::YieldRequested(passing.clone()),
            EventKind::AreaHandedOver(passing),
            EventKind::ClaimNarrowed(ClaimNarrowed {
                item: ItemId(7),
                member: ALICE,
                areas: BTreeSet::from([area("api:billing"), area("api:search")]),
            }),
            EventKind::WaitWithdrawn(WaitWithdrawn {
                area: area("api:billing"),
                from: ItemId(7),
                to: ItemId(4),
                reason: WithdrawReason::HolderChanged,
            }),
            EventKind::YieldUnescalated(YieldUnescalated {
                area: area("api:billing"),
                from: ItemId(7),
                to: ItemId(4),
                reason: UnescalatedReason::NoArbiters,
            }),
        ];
        let names: Vec<&str> = kinds.iter().map(EventKind::name).collect();
        assert_eq!(
            names,
            [
                "yield_requested",
                "area_handed_over",
                "claim_narrowed",
                "wait_withdrawn",
                "yield_unescalated"
            ]
        );
        for kind in &kinds {
            let value = serde_json::to_value(kind).unwrap();
            assert_eq!(value["kind"], kind.name());
            let back: EventKind = serde_json::from_value(value).unwrap();
            assert_eq!(&back, kind);
            assert_eq!(
                (
                    kind.message(),
                    kind.thread(),
                    kind.slot(),
                    kind.completion()
                ),
                (None, None, None, None)
            );
        }
        assert_eq!(
            serde_json::to_value(&kinds[0]).unwrap()["payload"],
            serde_json::json!({"area": "api:billing", "from": 7, "to": 4})
        );
        assert_eq!(
            serde_json::to_value(&kinds[2]).unwrap()["payload"],
            serde_json::json!({"item": 7, "member": 1, "areas": ["api:billing", "api:search"]})
        );
        assert_eq!(
            serde_json::to_value(&kinds[3]).unwrap()["payload"],
            serde_json::json!({"area": "api:billing", "from": 7, "to": 4, "reason": "holder_changed"})
        );
        assert_eq!(
            serde_json::to_value(&kinds[4]).unwrap()["payload"]["reason"],
            "no_arbiters"
        );
        assert!(kinds[0].members().is_empty() && kinds[1].members().is_empty());
        assert!(kinds[3].members().is_empty() && kinds[4].members().is_empty());
        assert_eq!(kinds[2].members(), BTreeSet::from([ALICE]));
    }

    fn report_kinds() -> Vec<EventKind> {
        use crate::report::{DurationBuckets, HookDurations, HookEventName, RefusalId, Tally as T};
        use crate::session::AgentLabel;
        let counts = DayCounts::new(
            std::collections::BTreeMap::from([(T::HeldBy, 2), (T::SwitchedOff, 1)]),
            vec![HookDurations {
                agent: AgentLabel::parse("neutral").unwrap(),
                event: HookEventName::parse("before_tool").unwrap(),
                buckets: DurationBuckets::new([3, 1, 0, 0, 0, 0, 0]),
            }],
        )
        .unwrap();
        vec![
            EventKind::HookReported(HookReported {
                member: ALICE,
                host: HostName::parse("laptop").unwrap(),
                day: ReportDay::parse("2026-03-02").unwrap(),
                counts,
            }),
            EventKind::FeedbackGiven(FeedbackGiven {
                member: BOB,
                about: Feedback::FalseRefusal {
                    refusal: RefusalId::parse("r-7f3a").unwrap(),
                    tally: Some(T::HeldBy),
                },
                reason: FeedbackReason::parse("the area was released").unwrap(),
            }),
            EventKind::FeedbackGiven(FeedbackGiven {
                member: BOB,
                about: Feedback::Conflict {
                    repo: RepoId::parse("api").unwrap(),
                    area: Some(area("api:billing")),
                },
                reason: FeedbackReason::parse("both changed the rounding").unwrap(),
            }),
            EventKind::PrStateReported(PrStateReported {
                pr: PrRef::parse("acme/widgets#7").unwrap(),
                mergeable: false,
            }),
        ]
    }

    #[test]
    fn report_events_carry_counts_kinds_and_areas_only_and_are_kept_between_their_member_and_admins()
     {
        let kinds = report_kinds();
        for kind in &kinds {
            let value = serde_json::to_value(kind).unwrap();
            assert_eq!(value["kind"], kind.name());
            let back: EventKind = serde_json::from_value(value).unwrap();
            assert_eq!(&back, kind);
            assert_eq!(
                (kind.message(), kind.thread(), kind.slot()),
                (None, None, None)
            );
        }
        assert_eq!(
            serde_json::to_value(&kinds[0]).unwrap()["payload"],
            serde_json::json!({
                "member": 1,
                "host": "laptop",
                "day": "2026-03-02",
                "counts": {"held_by": 2, "switched_off": 1},
                "durations": [
                    {"agent": "neutral", "event": "before_tool", "buckets": [3, 1, 0, 0, 0, 0, 0]}
                ],
            })
        );
        assert_eq!(
            serde_json::to_value(&kinds[1]).unwrap()["payload"],
            serde_json::json!({
                "member": 2,
                "about": {"kind": "false_refusal", "refusal": "r-7f3a", "tally": "held_by"},
                "reason": "the area was released",
            })
        );
        assert_eq!(
            serde_json::to_value(&kinds[2]).unwrap()["payload"]["about"],
            serde_json::json!({"kind": "conflict", "repo": "api", "area": "api:billing"})
        );
        assert_eq!(
            serde_json::to_value(&kinds[3]).unwrap()["payload"],
            serde_json::json!({"pr": "acme/widgets#7", "mergeable": false})
        );
        let private: Vec<Option<MemberId>> = kinds.iter().map(EventKind::private_to).collect();
        assert_eq!(private, [Some(ALICE), Some(BOB), Some(BOB), None]);
        assert_eq!(kinds[0].members(), BTreeSet::from([ALICE]));
        assert!(kinds[3].members().is_empty());
        let public = every_kind()
            .into_iter()
            .chain(slot_kinds())
            .chain(review_kinds())
            .chain(worktree_kinds())
            .all(|kind| kind.private_to().is_none());
        assert!(
            public,
            "only reports and feedback are kept private; worktree holds are on every member's board"
        );
    }

    fn worktree_kinds() -> Vec<EventKind> {
        use crate::worktree::{HolderKind, WorktreeName};
        let host = HostName::parse("laptop").unwrap();
        let worktree = WorktreeName::parse("worktree2").unwrap();
        let purpose = Purpose::parse("fix the rounding").unwrap();
        vec![
            EventKind::WorktreeTaken(WorktreeTaken {
                member: ALICE,
                host: host.clone(),
                worktree: worktree.clone(),
                holder: HolderKind::Agent,
                purpose: purpose.clone(),
            }),
            EventKind::WorktreeReleased(WorktreeReleased {
                member: ALICE,
                host: host.clone(),
                worktree: worktree.clone(),
                holder: HolderKind::Session,
                purpose: purpose.clone(),
                cause: WorktreeReleaseCause::Silent,
                by: None,
            }),
            EventKind::WorktreeReleased(WorktreeReleased {
                member: ALICE,
                host,
                worktree,
                holder: HolderKind::Agent,
                purpose,
                cause: WorktreeReleaseCause::Released,
                by: Some(BOB),
            }),
        ]
    }

    #[test]
    fn worktree_events_round_trip_and_carry_the_member_host_worktree_holder_kind_and_purpose_only()
    {
        let allowed = [
            "member", "host", "worktree", "holder", "purpose", "cause", "by",
        ];
        for kind in worktree_kinds() {
            let value = serde_json::to_value(&kind).unwrap();
            assert_eq!(value["kind"], kind.name());
            assert!(kind.name().starts_with("worktree_"));
            for field in value["payload"].as_object().unwrap().keys() {
                assert!(
                    allowed.contains(&field.as_str()),
                    "{} carries {field}",
                    kind.name()
                );
            }
            assert_eq!(
                (
                    kind.message(),
                    kind.thread(),
                    kind.slot(),
                    kind.completion()
                ),
                (None, None, None, None)
            );
            let back: EventKind = serde_json::from_value(value).unwrap();
            assert_eq!(back, kind);
        }
        let kinds = worktree_kinds();
        assert_eq!(
            serde_json::to_value(&kinds[0]).unwrap()["payload"],
            serde_json::json!({
                "member": 1,
                "host": "laptop",
                "worktree": "worktree2",
                "holder": "agent",
                "purpose": "fix the rounding",
            })
        );
        assert_eq!(
            serde_json::to_value(&kinds[1]).unwrap()["payload"]["cause"],
            "silent"
        );
        assert_eq!(kinds[1].members(), BTreeSet::from([ALICE]));
        assert_eq!(kinds[2].members(), BTreeSet::from([ALICE, BOB]));
        let bad = r#"{"kind":"worktree_taken","payload":{"member":1,"host":"laptop",
            "worktree":"../x","holder":"agent","purpose":"p"}}"#;
        assert!(serde_json::from_str::<EventKind>(bad).is_err());
    }

    #[test]
    fn a_stale_release_carries_the_item_its_holder_and_when_the_claim_was_last_seen() {
        let last_seen = OffsetDateTime::UNIX_EPOCH + time::Duration::days(20_000);
        let kind = EventKind::ReleasedStale(ReleasedStale {
            item: ItemId(4),
            member: BOB,
            last_seen,
        });
        let value = serde_json::to_value(&kind).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "kind": "released_stale",
                "payload": {"item": 4, "member": 2, "last_seen": "2024-10-04T00:00:00Z"},
            })
        );
        assert_eq!(kind.name(), "released_stale");
        assert!(parsed_names().iter().any(|name| name == "released_stale"));
        assert_eq!(kind.members(), BTreeSet::from([BOB]));
        assert_eq!(
            (kind.message(), kind.thread(), kind.slot()),
            (None, None, None)
        );
        assert_eq!(kind.private_to(), None, "every reader of the log sees it");
        assert_eq!(kind.completion(), None, "a release completes nothing");
        let back: EventKind = serde_json::from_value(value).unwrap();
        assert_eq!(back, kind);
    }

    #[test]
    fn areas_given_back_carry_the_item_its_holder_and_the_areas() {
        let kind = EventKind::AreasReturned(AreasReturned {
            item: ItemId(4),
            member: BOB,
            areas: BTreeSet::from([area("api:billing"), area("web:checkout")]),
        });
        let value = serde_json::to_value(&kind).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "kind": "areas_returned",
                "payload": {"item": 4, "member": 2, "areas": ["api:billing", "web:checkout"]},
            })
        );
        assert_eq!(kind.name(), "areas_returned");
        assert!(parsed_names().iter().any(|name| name == "areas_returned"));
        assert_eq!(kind.members(), BTreeSet::from([BOB]));
        assert_eq!(
            (kind.message(), kind.thread(), kind.slot()),
            (None, None, None)
        );
        assert_eq!(kind.private_to(), None, "every reader of the log sees it");
        assert_eq!(
            kind.completion(),
            None,
            "giving areas back completes nothing"
        );
        let back: EventKind = serde_json::from_value(value).unwrap();
        assert_eq!(back, kind);
    }

    #[test]
    fn areas_handed_on_carry_the_item_its_holder_the_areas_and_the_state() {
        let kind = EventKind::AreasHandedOn(AreasHandedOn {
            item: ItemId(4),
            member: BOB,
            areas: BTreeSet::from([area("api:billing"), area("web:checkout")]),
            state: SourceStatus::parse("Ready for QA").unwrap(),
        });
        let value = serde_json::to_value(&kind).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "kind": "areas_handed_on",
                "payload": {"item": 4, "member": 2, "areas": ["api:billing", "web:checkout"],
                            "state": "Ready for QA"},
            })
        );
        assert_eq!(kind.name(), "areas_handed_on");
        assert!(parsed_names().iter().any(|name| name == "areas_handed_on"));
        assert_eq!(kind.members(), BTreeSet::from([BOB]));
        assert_eq!(
            (kind.message(), kind.thread(), kind.slot()),
            (None, None, None)
        );
        assert_eq!(kind.private_to(), None, "every reader of the log sees it");
        assert_eq!(kind.completion(), None, "handing work on completes nothing");
        let back: EventKind = serde_json::from_value(value).unwrap();
        assert_eq!(back, kind);
    }

    #[test]
    fn a_claim_completes_by_its_holder_by_a_merge_or_by_its_trackers_close_and_nothing_else_does() {
        let completions: Vec<(&str, Option<(ItemId, MemberId)>)> = every_kind()
            .iter()
            .chain(review_kinds().iter())
            .map(|kind| (kind.name(), kind.completion()))
            .filter(|(_, done)| done.is_some())
            .collect();
        assert_eq!(
            completions,
            [
                ("completed", Some((ItemId(4), BOB))),
                ("completed_by_merge", Some((ItemId(4), ALICE))),
                ("completed_by_close", Some((ItemId(4), ALICE))),
            ]
        );
        assert_eq!(
            EventKind::COMPLETION_NAMES,
            ["completed", "completed_by_merge", "completed_by_close"]
        );
    }

    /// The names the derived parser of [`EventKind`] knows, read from the answer it gives a name
    /// it does not know: the parser is generated from the enum, so it lists every variant.
    fn parsed_names() -> Vec<String> {
        let unknown = serde_json::json!({"kind": "no_such_kind", "payload": {}});
        let error = serde_json::from_value::<EventKind>(unknown)
            .unwrap_err()
            .to_string();
        let (_, listed) = error
            .split_once("expected one of ")
            .unwrap_or_else(|| panic!("{error}"));
        listed
            .split(", ")
            .map(|name| name.trim_matches('`').to_owned())
            .collect()
    }

    #[test]
    fn each_kind_answers_to_a_name_the_parser_knows_and_the_parser_knows_each_name_once() {
        let names = parsed_names();
        let distinct: BTreeSet<&str> = names.iter().map(String::as_str).collect();
        assert_eq!(distinct.len(), names.len(), "{names:?}");
        for kind in every_kind().iter().chain(review_kinds().iter()) {
            assert!(distinct.contains(kind.name()), "{}", kind.name());
        }
    }

    #[test]
    fn every_kind_round_trips_under_its_name() {
        for kind in every_kind() {
            let value = serde_json::to_value(&kind).unwrap();
            assert_eq!(value["kind"], kind.name());
            assert!(value["payload"].is_object(), "{}", kind.name());
            let back: EventKind = serde_json::from_value(value).unwrap();
            assert_eq!(back, kind);
        }
    }

    #[test]
    fn values_serialise_in_their_text_forms() {
        let kinds = every_kind();
        let reserved = serde_json::to_value(&kinds[7]).unwrap();
        assert_eq!(
            reserved["payload"],
            serde_json::json!({
                "item": 4,
                "member": 2,
                "areas": ["api:search"],
                "paths": ["api:config/app.yaml"],
            })
        );
        let created = serde_json::to_value(&kinds[0]).unwrap();
        assert_eq!(created["payload"]["external_ref"], "gh:acme/web#12");
    }

    #[test]
    fn item_and_dependency_changes_carry_ids_and_author_only() {
        for kind in every_kind() {
            let allowed: &[&str] = match kind {
                EventKind::ItemUpdated(_) => &["item", "by"],
                EventKind::DependencyAdded(_) | EventKind::DependencyRemoved(_) => {
                    &["item", "blocked_by", "by"]
                }
                _ => continue,
            };
            let value = serde_json::to_value(&kind).unwrap();
            let fields: Vec<String> = value["payload"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
            for field in &fields {
                assert!(
                    allowed.contains(&field.as_str()),
                    "{} carries {field}",
                    kind.name()
                );
            }
        }
    }

    #[test]
    fn conversation_events_carry_ids_and_author_only() {
        for kind in every_kind() {
            if !matches!(
                kind,
                EventKind::ThreadStarted(_) | EventKind::MessagePosted(_) | EventKind::Acked(_)
            ) {
                continue;
            }
            let value = serde_json::to_value(&kind).unwrap();
            let fields: BTreeSet<String> = value["payload"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
            for field in &fields {
                assert!(
                    ["thread", "message", "author", "item", "by"].contains(&field.as_str()),
                    "{} carries {field}",
                    kind.name()
                );
            }
        }
    }

    fn both_again() -> BTreeSet<MemberId> {
        BTreeSet::from([ALICE, BOB])
    }

    #[test]
    fn wide_claim_events_carry_ids_areas_and_members_only() {
        for kind in every_kind() {
            let allowed: &[&str] = match kind {
                EventKind::WideClaimed(_) => &["item", "member", "areas"],
                EventKind::WideGrantedByAck(_) => &["grant", "item", "area", "by", "to", "decided"],
                _ => continue,
            };
            let value = serde_json::to_value(&kind).unwrap();
            let fields: Vec<String> = value["payload"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
            assert_eq!(fields.len(), allowed.len(), "{}", kind.name());
            for field in &fields {
                assert!(
                    allowed.contains(&field.as_str()),
                    "{} carries {field}",
                    kind.name()
                );
            }
        }
    }

    #[test]
    fn each_kind_names_its_members_and_its_thread() {
        let named: Vec<(BTreeSet<MemberId>, Option<ThreadId>)> = every_kind()
            .iter()
            .map(|kind| (kind.members(), kind.thread()))
            .collect();
        let messages: Vec<Option<MessageId>> =
            every_kind().iter().map(EventKind::message).collect();
        let mut expected = vec![None; 26];
        expected[11] = Some(MessageId(6));
        assert_eq!(messages, expected);
        let alice = BTreeSet::from([ALICE]);
        let bob = BTreeSet::from([BOB]);
        let both = BTreeSet::from([ALICE, BOB]);
        assert_eq!(
            named,
            [
                (alice.clone(), None),
                (alice.clone(), None),
                (alice.clone(), None),
                (both.clone(), None),
                (bob.clone(), None),
                (bob.clone(), None),
                (both.clone(), None),
                (bob, None),
                (both.clone(), None),
                (both, None),
                (alice.clone(), Some(ThreadId(5))),
                (alice.clone(), Some(ThreadId(5))),
                (alice.clone(), None),
                (BTreeSet::from([BOB]), None),
                (BTreeSet::from([BOB]), None),
                (alice.clone(), None),
                (BTreeSet::from([BOB]), Some(ThreadId(5))),
                (alice.clone(), None),
                (both_again(), None),
                (BTreeSet::from([BOB]), None),
                (alice, Some(ThreadId(5))),
                (both_again(), None),
                (BTreeSet::new(), None),
                (BTreeSet::new(), None),
                (BTreeSet::new(), Some(ThreadId(8))),
                (BTreeSet::from([ALICE]), None),
            ]
        );
    }

    #[test]
    fn what_yw_wrote_and_the_operators_acts_name_no_member() {
        let started = serde_json::to_value(&every_kind()[24]).unwrap();
        assert_eq!(
            started["payload"],
            serde_json::json!({"thread": 8, "author": null, "item": null})
        );
        let deleted = serde_json::to_value(&every_kind()[23]).unwrap();
        assert_eq!(
            deleted["payload"],
            serde_json::json!({"thread": 5, "by": null})
        );
        let pruned = serde_json::to_value(&every_kind()[22]).unwrap();
        assert_eq!(
            pruned["payload"],
            serde_json::json!({"counts": {"threads": 2, "messages": 5, "events": 40,
                                          "tracker_writes": 0, "forge_statuses": 0}})
        );
        let escalated = serde_json::to_value(&every_kind()[19]).unwrap();
        assert_eq!(
            escalated["payload"],
            serde_json::json!({"subject": {"item": 4}, "by": 2, "by_dibs": false})
        );
        let stored = r#"{"kind":"message_posted","payload":{"thread":1,"message":2,"author":7}}"#;
        let read: EventKind = serde_json::from_str(stored).unwrap();
        assert_eq!(read.members(), BTreeSet::from([MemberId(7)]));
    }

    #[test]
    fn an_escalation_says_whether_yw_raised_it_and_one_stored_before_was_asked_for() {
        let raised = EventKind::Escalated(Escalated {
            subject: EscalationSubject::Item(ItemId(4)),
            by: ALICE,
            by_dibs: true,
        });
        let value = serde_json::to_value(&raised).unwrap();
        assert_eq!(
            value["payload"],
            serde_json::json!({"subject": {"item": 4}, "by": 1, "by_dibs": true})
        );
        assert_eq!(serde_json::from_value::<EventKind>(value).unwrap(), raised);
        let before: EventKind = serde_json::from_value(serde_json::json!({
            "kind": "escalated",
            "payload": {"subject": {"item": 4}, "by": 1}
        }))
        .unwrap();
        assert_eq!(
            before,
            EventKind::Escalated(Escalated {
                subject: EscalationSubject::Item(ItemId(4)),
                by: ALICE,
                by_dibs: false,
            })
        );
    }

    #[test]
    fn a_grant_carries_who_decided_and_one_stored_before_was_the_holders() {
        let given = |decided| {
            EventKind::Granted(Granted {
                grant: GrantId(3),
                item: ItemId(4),
                area: area("api:billing"),
                from: ALICE,
                to: BOB,
                decided,
                asked_at: None,
            })
        };
        for (decided, name) in [
            (GrantDecision::Holder, "holder"),
            (GrantDecision::InReview, "in_review"),
            (GrantDecision::Waited, "waited"),
        ] {
            let value = serde_json::to_value(given(decided)).unwrap();
            assert_eq!(
                value["payload"],
                serde_json::json!({"grant": 3, "item": 4, "area": "api:billing",
                                   "from": 1, "to": 2, "decided": name})
            );
            let back: EventKind = serde_json::from_value(value).unwrap();
            assert_eq!(back, given(decided));
        }
        let before: EventKind = serde_json::from_value(serde_json::json!({
            "kind": "granted",
            "payload": {"grant": 3, "item": 4, "area": "api:billing", "from": 1, "to": 2}
        }))
        .unwrap();
        assert_eq!(before, given(GrantDecision::Holder));
    }

    #[test]
    fn a_grant_carries_when_its_request_was_asked_and_one_stored_without_it_was_asked_never() {
        let asked_at =
            OffsetDateTime::UNIX_EPOCH + time::Duration::days(20_000) + time::Duration::seconds(90);
        let answered = EventKind::Granted(Granted {
            grant: GrantId(3),
            item: ItemId(4),
            area: area("api:billing"),
            from: ALICE,
            to: BOB,
            decided: GrantDecision::Waited,
            asked_at: Some(asked_at),
        });
        let value = serde_json::to_value(&answered).unwrap();
        assert_eq!(
            value["payload"],
            serde_json::json!({"grant": 3, "item": 4, "area": "api:billing", "from": 1, "to": 2,
                               "decided": "waited", "asked_at": "2024-10-04T00:01:30Z"})
        );
        assert_eq!(
            serde_json::from_value::<EventKind>(value).unwrap(),
            answered
        );
        let before: EventKind = serde_json::from_value(serde_json::json!({
            "kind": "granted",
            "payload": {"grant": 3, "item": 4, "area": "api:billing", "from": 1, "to": 2,
                        "decided": "waited"}
        }))
        .unwrap();
        let EventKind::Granted(before) = before else {
            panic!("{before:?}");
        };
        assert_eq!(before.asked_at, None);
    }

    #[test]
    fn a_collisions_order_carries_its_kind_items_the_item_first_the_rule_and_whether_it_changed() {
        let items = BTreeSet::from([ItemId(4), ItemId(5)]);
        let ordered = |order, changed| {
            EventKind::OverlapOrdered(OverlapOrdered {
                kind: OverlapKind::Contract,
                items: items.clone(),
                order,
                changed,
            })
        };
        let decided = ordered(
            OverlapOrder::First {
                item: ItemId(5),
                because: OrderRule::Priority,
            },
            true,
        );
        let tied = ordered(OverlapOrder::Tied, false);
        for (kind, payload) in [
            (
                &decided,
                serde_json::json!({"kind": "contract", "items": [4, 5], "first": 5,
                                   "rule": "priority", "changed": true}),
            ),
            (
                &tied,
                serde_json::json!({"kind": "contract", "items": [4, 5], "first": null,
                                   "rule": "tied", "changed": false}),
            ),
        ] {
            let value = serde_json::to_value(kind).unwrap();
            assert_eq!(value["kind"], "overlap_ordered");
            assert_eq!(kind.name(), "overlap_ordered");
            assert_eq!(value["payload"], payload);
            assert_eq!(&serde_json::from_value::<EventKind>(value).unwrap(), kind);
            assert!(
                kind.members().is_empty(),
                "an order names items, not members"
            );
            assert_eq!(
                (
                    kind.message(),
                    kind.thread(),
                    kind.slot(),
                    kind.completion(),
                    kind.private_to()
                ),
                (None, None, None, None, None)
            );
        }
        let refused = serde_json::json!({
            "kind": "overlap_ordered",
            "payload": {"kind": "same_file", "items": [4, 5], "first": 4, "rule": "tied",
                        "changed": false}
        });
        assert!(serde_json::from_value::<EventKind>(refused).is_err());
    }

    #[test]
    fn an_order_is_recorded_for_an_overlap_that_carries_one_and_for_no_other() {
        let paths = BTreeSet::from([RepoPath::parse("api:config/app.yaml").unwrap()]);
        let items = BTreeSet::from([ItemId(4), ItemId(5)]);
        let unordered =
            Overlap::new(OverlapKind::SameFile, items.clone(), None, paths.clone()).unwrap();
        assert_eq!(OverlapOrdered::of(&unordered, false), None);
        let order = OverlapOrder::First {
            item: ItemId(4),
            because: OrderRule::Older,
        };
        let ordered = unordered.with_order(Some(order)).unwrap();
        assert_eq!(
            OverlapOrdered::of(&ordered, true),
            Some(OverlapOrdered {
                kind: OverlapKind::SameFile,
                items,
                order,
                changed: true,
            })
        );
    }

    #[test]
    fn a_wide_grant_by_ack_carries_who_acknowledged_and_one_stored_before_was_the_holders() {
        let given = |decided| {
            EventKind::WideGrantedByAck(WideGrantedByAck {
                grant: GrantId(3),
                item: ItemId(4),
                area: area("api:billing"),
                by: ALICE,
                to: BOB,
                decided,
            })
        };
        for (decided, name) in [
            (GrantDecision::Holder, "holder"),
            (GrantDecision::Untouched, "untouched"),
            (GrantDecision::Waited, "waited"),
        ] {
            let value = serde_json::to_value(given(decided)).unwrap();
            assert_eq!(
                value["payload"],
                serde_json::json!({"grant": 3, "item": 4, "area": "api:billing",
                                   "by": 1, "to": 2, "decided": name})
            );
            let back: EventKind = serde_json::from_value(value).unwrap();
            assert_eq!(back, given(decided));
        }
        let before: EventKind = serde_json::from_value(serde_json::json!({
            "kind": "wide_granted_by_ack",
            "payload": {"grant": 3, "item": 4, "area": "api:billing", "by": 1, "to": 2}
        }))
        .unwrap();
        assert_eq!(before, given(GrantDecision::Holder));
    }

    #[test]
    fn a_revoke_names_who_revoked_and_one_stored_before_names_nobody() {
        let ended = |cause, by| {
            EventKind::GrantRevoked(GrantRevoked {
                grant: GrantId(3),
                item: ItemId(4),
                area: area("api:billing"),
                from: ALICE,
                to: BOB,
                cause,
                by,
            })
        };
        let revoked = ended(GrantEnd::Revoked, Some(MemberId(9)));
        let value = serde_json::to_value(&revoked).unwrap();
        assert_eq!(
            value["payload"],
            serde_json::json!({"grant": 3, "item": 4, "area": "api:billing",
                               "from": 1, "to": 2, "cause": "revoked", "by": 9})
        );
        assert_eq!(serde_json::from_value::<EventKind>(value).unwrap(), revoked);
        assert_eq!(revoked.members(), BTreeSet::from([ALICE, BOB, MemberId(9)]));
        let before: EventKind = serde_json::from_value(serde_json::json!({
            "kind": "grant_revoked",
            "payload": {"grant": 3, "item": 4, "area": "api:billing", "from": 1, "to": 2,
                        "cause": "revoked"}
        }))
        .unwrap();
        assert_eq!(before, ended(GrantEnd::Revoked, None));
        assert_eq!(
            ended(GrantEnd::GrantorLeft, None).members(),
            BTreeSet::from([ALICE, BOB])
        );
    }

    #[test]
    fn an_invalid_value_in_a_payload_is_refused_on_reading() {
        let text = r#"{"kind":"released","payload":{"item":1,"member":2}}"#;
        assert!(serde_json::from_str::<EventKind>(text).is_ok());
        let bad_area =
            r#"{"kind":"reserved","payload":{"item":1,"member":2,"areas":["Api:x"],"paths":[]}}"#;
        assert!(serde_json::from_str::<EventKind>(bad_area).is_err());
    }
}
