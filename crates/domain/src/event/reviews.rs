//! What the events of reviews and pull requests tell.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::commit::CommitSha;
use crate::ids::{ItemId, MemberId};
use crate::review::PrRef;

/// A claim's holder recorded a pull request on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewStarted {
    /// The item.
    pub item: ItemId,
    /// The member holding it.
    pub member: MemberId,
    /// Every pull request the claim records now.
    pub prs: BTreeSet<PrRef>,
}

/// The merge of a pull request a claim recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrMerged {
    /// The item of the claim.
    pub item: ItemId,
    /// The member holding it.
    pub member: MemberId,
    /// The pull request.
    pub pr: PrRef,
    /// Whether the merge delivered the work: a merge into a branch of another pull request does not.
    /// `None` in an event of before events said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivered: Option<bool>,
}

/// A pull request a claim recorded, closed without a merge or taken back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrReported {
    /// The item of the claim.
    pub item: ItemId,
    /// The member holding it.
    pub member: MemberId,
    /// The pull request.
    pub pr: PrRef,
}

/// A claim's review ended and its holder works on it again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewEnded {
    /// The item.
    pub item: ItemId,
    /// The member holding it.
    pub member: MemberId,
    /// Who ended it by taking its last pull request back; `None` when that one was closed or merged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<MemberId>,
}

/// An integration reported whether a pull request merges cleanly into its base, and that differs
/// from what it reported last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrStateReported {
    /// The pull request.
    pub pr: PrRef,
    /// Whether it merges without a conflict.
    pub mergeable: bool,
}

/// The tracker answered a last commit of a pull request that is not the one known before, or that a
/// pull request known as closed is not closed any more. It is told of the pull requests of the items,
/// held or done, that are open or merged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrHeadChanged {
    /// The pull request.
    pub pr: PrRef,
    /// The commit it is at.
    pub head: CommitSha,
}
