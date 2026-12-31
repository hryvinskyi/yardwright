//! Whose token files the labels of a pull request, as the events of its item tell it.

use yw_domain::event::EventKind;
use yw_domain::ids::MemberId;
use yw_domain::review::PrRef;

/// Who last recorded a pull request on the item, or whether the holder dropped it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LabelAssociation {
    Member(MemberId),
    Dropped,
}

/// What an item event says about who can file labels for this pull request.
pub(crate) fn label_association(event: &EventKind, pr: &PrRef) -> Option<LabelAssociation> {
    match event {
        EventKind::ReviewStarted(review) if review.prs.contains(pr) => {
            Some(LabelAssociation::Member(review.member))
        }
        EventKind::PrMerged(merge) if merge.pr == *pr => {
            Some(LabelAssociation::Member(merge.member))
        }
        EventKind::PrClosed(report) if report.pr == *pr => {
            Some(LabelAssociation::Member(report.member))
        }
        EventKind::PrDropped(report) if report.pr == *pr => Some(LabelAssociation::Dropped),
        EventKind::ItemCreated(_)
        | EventKind::Claimed(_)
        | EventKind::Renewed(_)
        | EventKind::TakenOver(_)
        | EventKind::Released(_)
        | EventKind::Completed(_)
        | EventKind::ItemReopened(_)
        | EventKind::ForceReleased(_)
        | EventKind::ReleasedStale(_)
        | EventKind::AreasReturned(_)
        | EventKind::AreasHandedOn(_)
        | EventKind::Reserved(_)
        | EventKind::Granted(_)
        | EventKind::GrantRevoked(_)
        | EventKind::ThreadStarted(_)
        | EventKind::MessagePosted(_)
        | EventKind::SettingsChanged(_)
        | EventKind::ItemUpdated(_)
        | EventKind::DependencyAdded(_)
        | EventKind::DependencyRemoved(_)
        | EventKind::Acked(_)
        | EventKind::WideClaimed(_)
        | EventKind::WideGrantedByAck(_)
        | EventKind::SlotTaken(_)
        | EventKind::SlotRenewed(_)
        | EventKind::SlotQueued(_)
        | EventKind::SlotLeft(_)
        | EventKind::SlotOffered(_)
        | EventKind::SlotOfferLapsed(_)
        | EventKind::SlotReleased(_)
        | EventKind::SlotExpired(_)
        | EventKind::SlotForceReleased(_)
        | EventKind::SlotStalled(_)
        | EventKind::SlotResumed(_)
        | EventKind::SlotStallTakenOver(_)
        | EventKind::Escalated(_)
        | EventKind::MemberRemoved(_)
        | EventKind::ProjectChanged(_)
        | EventKind::MemberRoleChanged(_)
        | EventKind::MemberJoined(_)
        | EventKind::InvitationMade(_)
        | EventKind::InvitationWithdrawn(_)
        | EventKind::ProjectEnding(_)
        | EventKind::ProjectKept(_)
        | EventKind::Pruned(_)
        | EventKind::ThreadDeleted(_)
        | EventKind::ReviewStarted(_)
        | EventKind::PrMerged(_)
        | EventKind::PrClosed(_)
        | EventKind::PrDropped(_)
        | EventKind::ReviewEnded(_)
        | EventKind::CompletedByMerge(_)
        | EventKind::CompletedByClose(_)
        | EventKind::BranchRecorded(_)
        | EventKind::FootprintChanged(_)
        | EventKind::OverlapFound(_)
        | EventKind::OverlapOrdered(_)
        | EventKind::YieldRequested(_)
        | EventKind::AreaHandedOver(_)
        | EventKind::ClaimNarrowed(_)
        | EventKind::ClaimPassed(_)
        | EventKind::WaitWithdrawn(_)
        | EventKind::YieldUnescalated(_)
        | EventKind::HookReported(_)
        | EventKind::FeedbackGiven(_)
        | EventKind::PrStateReported(_)
        | EventKind::PrHeadChanged(_)
        | EventKind::WorktreeTaken(_)
        | EventKind::WorktreeReleased(_)
        | EventKind::RunMoved(_)
        | EventKind::CandidateMoved(_)
        | EventKind::DocumentChanged(_)
        | EventKind::ItemChanged(_)
        | EventKind::ItemMoved(_)
        | EventKind::HoldSet(_)
        | EventKind::HoldLifted(_)
        | EventKind::NoteAdded(_)
        | EventKind::NoteChanged(_)
        | EventKind::NoteRemoved(_)
        | EventKind::NoteReacted(_)
        | EventKind::FileAttached(_)
        | EventKind::FileRemoved(_)
        | EventKind::Linked(_)
        | EventKind::Unlinked(_)
        | EventKind::ItemDropped(_)
        | EventKind::StageChanged(_)
        | EventKind::EvidenceGiven(_)
        | EventKind::QaTold(_)
        | EventKind::ItemPublished(_)
        | EventKind::LabelChanged(_) => None,
    }
}
