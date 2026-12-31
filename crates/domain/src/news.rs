//! News: what happened to an item, as told to a member who follows it and did not do it.

use crate::event::EventKind;
use crate::ids::MemberId;

/// The member, for what they did here and yw did not only read in the tracker with their token.
const fn here(by: MemberId, from_tracker: bool) -> Option<MemberId> {
    if from_tracker { None } else { Some(by) }
}

impl EventKind {
    /// Whether the event is news of the items it names: what they say, who works on them and how
    /// far that got. Their place in the queue, the areas of a claim and a change to a note already
    /// told are not.
    pub const fn is_news(&self) -> bool {
        match self {
            Self::Claimed(_)
            | Self::TakenOver(_)
            | Self::Released(_)
            | Self::Completed(_)
            | Self::ItemReopened(_)
            | Self::ForceReleased(_)
            | Self::ReleasedStale(_)
            | Self::ItemUpdated(_)
            | Self::DependencyAdded(_)
            | Self::DependencyRemoved(_)
            | Self::ReviewStarted(_)
            | Self::ReviewEnded(_)
            | Self::CompletedByMerge(_)
            | Self::CompletedByClose(_)
            | Self::ItemChanged(_)
            | Self::HoldSet(_)
            | Self::HoldLifted(_)
            | Self::NoteAdded(_)
            | Self::FileAttached(_)
            | Self::Linked(_)
            | Self::Unlinked(_)
            | Self::ItemDropped(_)
            | Self::StageChanged(_)
            | Self::QaTold(_) => true,
            Self::ItemCreated(_)
            | Self::Renewed(_)
            | Self::AreasReturned(_)
            | Self::AreasHandedOn(_)
            | Self::Reserved(_)
            | Self::Granted(_)
            | Self::GrantRevoked(_)
            | Self::ThreadStarted(_)
            | Self::MessagePosted(_)
            | Self::SettingsChanged(_)
            | Self::LabelChanged(_)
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
            | Self::PrMerged(_)
            | Self::PrClosed(_)
            | Self::PrDropped(_)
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
            | Self::ItemMoved(_)
            | Self::NoteChanged(_)
            | Self::NoteRemoved(_)
            | Self::NoteReacted(_)
            | Self::FileRemoved(_)
            | Self::EvidenceGiven(_)
            | Self::ItemPublished(_) => false,
        }
    }

    /// The member whose act the event is; `None` for what a merge, the tracker, the server itself or
    /// its operator did, whomever the event names, and for what the event does not tell apart from
    /// that.
    pub const fn done_by(&self) -> Option<MemberId> {
        match self {
            Self::Claimed(e) => Some(e.member),
            Self::Renewed(e) => Some(e.member),
            Self::TakenOver(e) => Some(e.member),
            Self::Released(e) => Some(e.member),
            Self::Completed(e) => Some(e.member),
            Self::Reserved(e) => Some(e.member),
            Self::WideClaimed(e) => Some(e.member),
            Self::SlotTaken(e) => Some(e.member),
            Self::SlotRenewed(e) => Some(e.member),
            Self::SlotQueued(e) => Some(e.member),
            Self::SlotReleased(e) => Some(e.member),
            Self::SlotStallTakenOver(e) => Some(e.member),
            Self::ReviewStarted(e) => Some(e.member),
            Self::PrDropped(e) => Some(e.member),
            Self::BranchRecorded(e) => Some(e.member),
            Self::ClaimNarrowed(e) => Some(e.member),
            Self::ClaimPassed(e) => Some(e.member),
            Self::HookReported(e) => Some(e.member),
            Self::FeedbackGiven(e) => Some(e.member),
            Self::WorktreeTaken(e) => Some(e.member),
            Self::RunMoved(e) => Some(e.member),
            Self::CandidateMoved(e) => Some(e.by),
            Self::DocumentChanged(e) => e.done_by(),
            Self::ItemCreated(e) => Some(e.by),
            Self::ItemReopened(e) => Some(e.by),
            Self::SettingsChanged(e) => Some(e.by),
            Self::LabelChanged(e) => Some(e.by),
            Self::DependencyAdded(e) => Some(e.by),
            Self::DependencyRemoved(e) => Some(e.by),
            Self::Acked(e) => Some(e.by),
            Self::WideGrantedByAck(e) => Some(e.by),
            Self::ItemChanged(e) => Some(e.by),
            Self::ItemMoved(e) => Some(e.by),
            Self::HoldSet(e) => Some(e.by),
            Self::NoteChanged(e) => Some(e.by),
            Self::NoteRemoved(e) => Some(e.by),
            Self::NoteReacted(e) => Some(e.by),
            Self::FileAttached(e) | Self::FileRemoved(e) => Some(e.by),
            Self::Linked(e) => Some(e.by),
            Self::Unlinked(e) => Some(e.by),
            Self::ItemDropped(e) => Some(e.by),
            Self::EvidenceGiven(e) => Some(e.by),
            Self::QaTold(e) => Some(e.by),
            Self::ForceReleased(e) => e.by,
            Self::GrantRevoked(e) => e.by,
            Self::SlotForceReleased(e) => e.by,
            Self::MemberRemoved(e) => e.by,
            Self::ProjectChanged(e) => e.by,
            Self::MemberRoleChanged(e) => Some(e.by),
            Self::MemberJoined(e) => Some(e.member),
            Self::InvitationMade(e) => Some(e.by),
            Self::InvitationWithdrawn(e) => Some(e.by),
            Self::ProjectEnding(e) => e.by,
            Self::ProjectKept(e) => e.by,
            Self::ThreadDeleted(e) => e.by,
            Self::WorktreeReleased(e) => e.by,
            Self::HoldLifted(e) => e.by,
            Self::ReviewEnded(e) => e.by,
            Self::Granted(e) => Some(e.from),
            Self::ThreadStarted(e) => e.author,
            Self::MessagePosted(e) => e.author,
            Self::Escalated(e) => {
                if e.by_dibs {
                    None
                } else {
                    Some(e.by)
                }
            }
            Self::NoteAdded(e) => here(e.by, e.from_tracker),
            Self::ItemUpdated(e) => here(e.by, e.from_tracker),
            Self::StageChanged(e) => here(e.by, e.from_tracker),
            Self::ReleasedStale(_)
            | Self::AreasReturned(_)
            | Self::AreasHandedOn(_)
            | Self::SlotLeft(_)
            | Self::SlotOffered(_)
            | Self::SlotOfferLapsed(_)
            | Self::SlotExpired(_)
            | Self::SlotStalled(_)
            | Self::SlotResumed(_)
            | Self::Pruned(_)
            | Self::PrMerged(_)
            | Self::PrClosed(_)
            | Self::CompletedByMerge(_)
            | Self::CompletedByClose(_)
            | Self::FootprintChanged(_)
            | Self::OverlapFound(_)
            | Self::OverlapOrdered(_)
            | Self::YieldRequested(_)
            | Self::AreaHandedOver(_)
            | Self::WaitWithdrawn(_)
            | Self::YieldUnescalated(_)
            | Self::PrStateReported(_)
            | Self::PrHeadChanged(_)
            | Self::ItemPublished(_) => None,
        }
    }

    /// Whether the event is news to `member`: news of an item, and not their own act.
    pub fn is_news_to(&self, member: MemberId) -> bool {
        self.is_news() && self.done_by() != Some(member)
    }
}

#[cfg(test)]
#[path = "news_tests.rs"]
mod tests;
