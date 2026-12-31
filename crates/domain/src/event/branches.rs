//! What the events of branches tell, and of the changes in them that meet.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::ids::{ItemId, MemberId};
use crate::paths::RepoPath;
use crate::radar::{BranchName, BranchSourceKind, Overlap, OverlapKind, OverlapOrder};
use crate::repo::RepoId;
use crate::review::PrRef;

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
