//! What the events of a claim tell, from its beginning to its end.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::area::QualifiedArea;
use crate::ids::{ItemId, MemberId, SessionId};
use crate::run::RunKey;
use crate::session::HostName;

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
