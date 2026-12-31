//! What the events about areas tell: grants of them, the waits for them, and how they pass from one claim to another.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::area::QualifiedArea;
use crate::grant::GrantDecision;
use crate::handover::WithdrawReason;
use crate::ids::{GrantId, ItemId, MemberId};
use crate::item::SourceStatus;
use crate::paths::RepoPath;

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
