//! Where the project's work stands: the claims, the slots, and the overlaps between claims.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::item::{ExternalRef, Title};
use yw_domain::paths::RepoPath;
use yw_domain::radar::OverlapKind;
use yw_domain::review::PrRef;

use crate::api::{HeldItem, Hold, OpenEscalation, OwnWorktreePool, ReadyList, Slot, WideClaim};

/// `GET /v1/status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// Live claims.
    pub live: Vec<HeldItem>,
    /// Stale claims.
    pub stale: Vec<HeldItem>,
    /// Areas the live claims hold.
    pub holds: Vec<Hold>,
    /// The live wide claims, with where each of their areas stands.
    #[serde(default)]
    pub wide: Vec<WideClaim>,
    /// The caller's ready list.
    #[serde(default)]
    pub ready: ReadyList,
    /// Every declared slot with its group's hold, queue and offer.
    #[serde(default)]
    pub slots: Vec<Slot>,
    /// The escalations the caller may read that no arbiter has acknowledged yet, newest first.
    #[serde(default)]
    pub escalations: Vec<OpenEscalation>,
    /// Since when the project's integrations have not called, once that counts as silent.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub integration_silent_since: Option<OffsetDateTime>,
    /// The overlaps between live claims and the moved bases under them.
    #[serde(default)]
    pub overlaps: Vec<OverlapInfo>,
    /// The caller's own worktree pools with a hold; empty from a server that lends none.
    #[serde(default)]
    pub worktrees: Vec<OwnWorktreePool>,
}

impl Status {
    /// The pull requests whose merges moved the base under the branch of the claim on `item`, from
    /// the overlaps of kind `main_moved` that name it: in pull request order, each once.
    pub fn moved_bases(&self, item: ItemId) -> Vec<PrRef> {
        self.overlaps
            .iter()
            .filter(|overlap| overlap.kind == OverlapKind::MainMoved)
            .filter(|overlap| overlap.items.iter().any(|party| party.id == item))
            .filter_map(|overlap| overlap.pr.clone())
            .collect::<BTreeSet<PrRef>>()
            .into_iter()
            .collect()
    }
}

/// An overlap the radar found between live claims, or a base a merge moved under one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlapInfo {
    /// Its kind.
    pub kind: OverlapKind,
    /// The items it names, each with its holder.
    pub items: Vec<OverlapParty>,
    /// The merged pull request of a moved base.
    #[serde(default)]
    pub pr: Option<PrRef>,
    /// The paths it is on.
    pub paths: BTreeSet<RepoPath>,
}

/// One item an overlap names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlapParty {
    /// The item's local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref", default)]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// The holder of its claim.
    pub holder: Handle,
}
