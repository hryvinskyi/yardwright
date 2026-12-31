//! What yw tells a member when time alone ended something of theirs among the slots: their hold
//! expired, or the slot offered to them lapsed and they left the queue. Nobody acts when that
//! happens, so nobody else would tell them.

use crate::event::EventKind;
use crate::ids::MemberId;
use crate::slot::spec::SlotName;

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotNoticeKind {
    /// The member's hold reached its expiry.
    HoldExpired,
    /// The slot offered to the member lapsed untaken; they are out of the queue.
    OfferLapsed,
}

/// One member to be told about one slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotNotice {
    /// Whom to tell.
    pub member: MemberId,
    /// The slot.
    pub slot: SlotName,
    /// What happened.
    pub kind: SlotNoticeKind,
}

/// The notices the slot events of one change owe, in the order of the events: one to the holder of
/// each hold that expired and one to the member of each offer that lapsed. Every other event owes
/// none.
pub fn notices_owed(events: &[EventKind]) -> Vec<SlotNotice> {
    events
        .iter()
        .filter_map(|event| {
            let (member, slot, kind) = match event {
                EventKind::SlotExpired(e) => (e.member, &e.slot, SlotNoticeKind::HoldExpired),
                EventKind::SlotOfferLapsed(e) => (e.member, &e.slot, SlotNoticeKind::OfferLapsed),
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
                | EventKind::SlotReleased(_)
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
                | EventKind::LabelChanged(_) => return None,
            };
            Some(SlotNotice {
                member,
                slot: slot.clone(),
                kind,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{SlotMember, SlotReleased};
    use crate::testing::{ALICE, BOB};

    #[test]
    fn an_expiry_and_a_lapse_each_owe_their_member_one_notice() {
        let slot = SlotName::parse("deploy:prod").unwrap();
        let one = |member| SlotMember {
            slot: slot.clone(),
            member,
        };
        let events = vec![
            EventKind::SlotExpired(one(ALICE)),
            EventKind::SlotOffered(one(BOB)),
            EventKind::SlotReleased(SlotReleased {
                slot: slot.clone(),
                member: BOB,
                exit: None,
            }),
            EventKind::SlotOfferLapsed(one(BOB)),
            EventKind::SlotLeft(one(ALICE)),
        ];
        assert_eq!(
            notices_owed(&events),
            [
                SlotNotice {
                    member: ALICE,
                    slot: slot.clone(),
                    kind: SlotNoticeKind::HoldExpired
                },
                SlotNotice {
                    member: BOB,
                    slot,
                    kind: SlotNoticeKind::OfferLapsed
                },
            ]
        );
        assert!(notices_owed(&[]).is_empty());
    }
}
