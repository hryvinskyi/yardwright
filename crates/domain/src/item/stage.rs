//! How far an item's work got, and the one table every event moves it through.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::ItemStatus;
use super::error::ItemError;
use crate::event::EventKind;

/// How far an item's work got. Bound to the claim state: `open` goes with an open item;
/// `claimed`, `in_review` and `ready_for_qa` with a claimed one; `closed` with a done or dropped
/// one. Whether the item is published in a tracker is not a stage: its reference says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Nobody works on it.
    Open,
    /// A member works on it.
    Claimed,
    /// Its work waits in pull requests.
    InReview,
    /// Its work waits to be checked.
    ReadyForQa,
    /// Done or dropped.
    Closed,
}

impl Stage {
    /// Every stage, in the order work goes through them.
    pub const ALL: [Self; 5] = [
        Self::Open,
        Self::Claimed,
        Self::InReview,
        Self::ReadyForQa,
        Self::Closed,
    ];

    /// The stable name (`open`, `claimed`, `in_review`, `ready_for_qa`, `closed`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Claimed => "claimed",
            Self::InReview => "in_review",
            Self::ReadyForQa => "ready_for_qa",
            Self::Closed => "closed",
        }
    }

    /// Parses a stage by its stable name.
    ///
    /// # Errors
    /// [`ItemError::StageName`] for any other text.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        Self::ALL
            .into_iter()
            .find(|stage| stage.as_str() == text)
            .ok_or(ItemError::StageName)
    }

    /// Whether an item in claim state `status` may be at this stage.
    pub const fn admits(self, status: ItemStatus) -> bool {
        matches!(
            (self, status),
            (Self::Open, ItemStatus::Open)
                | (
                    Self::Claimed | Self::InReview | Self::ReadyForQa,
                    ItemStatus::Claimed
                )
                | (Self::Closed, ItemStatus::Done | ItemStatus::Dropped)
        )
    }

    /// Whether a member may move a claimed item to this stage: on to `ready_for_qa`, or back to
    /// `claimed`. `in_review` is reached only by recording a pull request for review.
    pub(super) const fn is_member_target(self) -> bool {
        matches!(self, Self::Claimed | Self::ReadyForQa)
    }
}

impl fmt::Display for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What a kind of event does to the stage of the item it is about.
enum Move {
    /// Leaves it where it is.
    Stays,
    /// Moves it to a stage.
    To(Stage),
    /// Puts its work in review, unless the work already waits to be checked.
    Review,
}

/// The transition table: one row for every kind of event.
const fn row(kind: &EventKind) -> Move {
    match kind {
        EventKind::Claimed(_) | EventKind::ItemReopened(_) | EventKind::ReviewEnded(_) => {
            Move::To(Stage::Claimed)
        }
        EventKind::Released(_) | EventKind::ForceReleased(_) | EventKind::ReleasedStale(_) => {
            Move::To(Stage::Open)
        }
        EventKind::ReviewStarted(_) => Move::Review,
        EventKind::AreasHandedOn(_) => Move::To(Stage::ReadyForQa),
        EventKind::Completed(_)
        | EventKind::CompletedByMerge(_)
        | EventKind::CompletedByClose(_)
        | EventKind::ItemDropped(_) => Move::To(Stage::Closed),
        EventKind::StageChanged(changed) => Move::To(changed.to),
        // A takeover or a renewal keeps the claim, a pull request's end is followed by
        // `review_ended` when it ends the review, and a holder giving areas up by hand is not a
        // check of the work.
        EventKind::TakenOver(_)
        | EventKind::Renewed(_)
        | EventKind::PrMerged(_)
        | EventKind::PrClosed(_)
        | EventKind::PrDropped(_)
        | EventKind::ClaimNarrowed(_)
        | EventKind::ClaimPassed(_)
        | EventKind::ItemCreated(_)
        | EventKind::ItemUpdated(_)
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
        | EventKind::EvidenceGiven(_)
        | EventKind::QaTold(_)
        | EventKind::ItemPublished(_)
        | EventKind::AreasReturned(_)
        | EventKind::Reserved(_)
        | EventKind::Granted(_)
        | EventKind::GrantRevoked(_)
        | EventKind::ThreadStarted(_)
        | EventKind::MessagePosted(_)
        | EventKind::SettingsChanged(_)
        | EventKind::LabelChanged(_)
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
        | EventKind::BranchRecorded(_)
        | EventKind::FootprintChanged(_)
        | EventKind::OverlapFound(_)
        | EventKind::OverlapOrdered(_)
        | EventKind::YieldRequested(_)
        | EventKind::AreaHandedOver(_)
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
        | EventKind::DocumentChanged(_) => Move::Stays,
    }
}

/// Whether an event of `kind` may move the stage of the item it is about.
pub fn moves_stage(kind: &EventKind) -> bool {
    !matches!(row(kind), Move::Stays)
}

/// Whether an event of `kind` puts the item it is about back to work, whatever stage it was at.
pub fn returns_work(kind: &EventKind) -> bool {
    matches!(row(kind), Move::To(Stage::Claimed))
}

/// The stage of the item `kind` is about, once it happened, given the stage it was at.
pub fn stage_after(stage: Stage, kind: &EventKind) -> Stage {
    match row(kind) {
        Move::Stays => stage,
        Move::To(next) => next,
        Move::Review if stage == Stage::ReadyForQa => Stage::ReadyForQa,
        Move::Review => Stage::InReview,
    }
}
