//! What the events of slots tell.

use serde::{Deserialize, Serialize};

use crate::ids::MemberId;
use crate::slot::{Purpose, RunExit, SlotName};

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
