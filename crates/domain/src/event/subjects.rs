//! What an event is about: the items, the members, the conversation and the slot it names.

use std::collections::BTreeSet;

use super::{
    AreaPassing, AreasHandedOn, AreasReturned, AuthoredNote, BranchRecorded, ClaimNarrowed,
    ClaimPassed, Claimed, Completed, CompletedByClose, CompletedByMerge, DependencyAdded,
    DependencyRemoved, Escalated, EventKind, EvidenceGiven, FootprintChanged, ForceReleased,
    GrantRevoked, Granted, HandledFile, HoldLifted, HoldSet, ItemChanged, ItemCreated, ItemMoved,
    ItemPublished, ItemReopened, ItemUpdated, NoteAdded, OverlapFound, OverlapOrdered, PrMerged,
    PrReported, QaTold, Released, ReleasedStale, Renewed, Reserved, ReviewEnded, ReviewStarted,
    SlotForceReleased, SlotMember, SlotQueued, SlotReleased, SlotStallTakenOver, SlotTaken,
    StageChanged, TakenOver, WaitWithdrawn, WideClaimed, WideGrantedByAck, YieldUnescalated,
};
use crate::escalation::EscalationSubject;
use crate::ids::{ItemId, MemberId, MessageId, ThreadId};
use crate::slot::SlotName;

impl EventKind {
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
            | Self::CandidateMoved(_)
            | Self::DocumentChanged(_)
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
            Self::CandidateMoved(e) => vec![Some(e.by)],
            Self::DocumentChanged(e) => e.members().map(Some).collect(),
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
}
