//! One work item as whoever works on it reads it: its fields and claim, and what is known around it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::handle::Handle;
use yw_domain::ids::{HoldId, ItemId, NoteId};
use yw_domain::item::{
    ExternalRef, HoldKind, ItemStatus, LinkKind, QaResult, QaStanding, Severity, Stage, Title,
};
use yw_domain::label::LabelName;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_domain::review::PrRef;
use yw_domain::run::order::ItemDigest;

use super::{Claim, Item, ItemFile, ItemReaction};

/// `GET /v1/items/{id}`: an item and its claim, live or stale, and its context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemDetail {
    /// The item.
    pub item: Item,
    /// Its claim.
    pub claim: Option<Claim>,
    /// The digest of what it says to do, which the order of a run names too. `None` from a server
    /// that takes no such orders. It is for yw alone, so it is not among what yw prints.
    #[serde(default, skip_serializing)]
    pub digest: Option<ItemDigest>,
    /// What an agent reads to work on it; `None` from a server older than the item's context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<ItemContext>,
}

/// An item as an agent reads it to work on it, within the size of one answer: each list says how
/// many of its entries the answer left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemContext {
    /// How far its work got.
    pub stage: Stage,
    /// How severe the problem is.
    pub severity: Option<Severity>,
    /// Its module.
    pub module: Option<String>,
    /// Where its symptom was reported.
    pub environment: Option<String>,
    /// The kind of work it is.
    pub work_type: Option<String>,
    /// Its labels; none from a server that has no labels.
    #[serde(default)]
    pub labels: BTreeSet<LabelName>,
    /// What it is about; empty when nobody wrote it.
    pub summary: String,
    /// The tracker's page for it.
    pub link: Option<String>,
    /// Why it is not ready.
    pub holds: Vec<ItemHold>,
    /// How many holds the answer left out.
    pub holds_left_out: usize,
    /// What the last check of its work came to; `None` when it was not checked, and from a server
    /// that records no checks.
    #[serde(default)]
    pub qa: Option<ItemQa>,
    /// Its pull requests and their state.
    pub pull_requests: Vec<ItemPullRequest>,
    /// How many of its first pull requests the answer left out.
    pub pull_requests_left_out: usize,
    /// The item it is part of.
    #[serde(default)]
    pub parent: Option<RelatedItem>,
    /// How many of its subtasks are done, of all of them, shown or not; `None` when there is none
    /// to count.
    #[serde(default)]
    pub subtask_count: Option<SubtaskCount>,
    /// What is part of it, in queue order.
    #[serde(default)]
    pub subtasks: Vec<RelatedItem>,
    /// How many of the last subtasks the answer left out.
    #[serde(default)]
    pub subtasks_left_out: usize,
    /// What it is blocked by, finished items among them.
    #[serde(default)]
    pub waits_for: Vec<RelatedItem>,
    /// How many of those the answer left out.
    #[serde(default)]
    pub waits_for_left_out: usize,
    /// What is blocked by it.
    #[serde(default)]
    pub holds_back: Vec<RelatedItem>,
    /// How many of those the answer left out.
    #[serde(default)]
    pub holds_back_left_out: usize,
    /// Its links to other items.
    pub links: Vec<ItemLink>,
    /// How many links the answer left out.
    pub links_left_out: usize,
    /// What its claim's branches change.
    pub footprints: Vec<ItemFootprint>,
    /// How many footprints the answer left out.
    pub footprints_left_out: usize,
    /// The files attached to the item itself, in the order they were attached.
    #[serde(default)]
    pub files: Vec<ItemFile>,
    /// How many of those the answer left out.
    #[serde(default)]
    pub files_left_out: usize,
    /// The start of each piece of evidence given on it, oldest first.
    pub evidence: Vec<ItemEvidence>,
    /// How many of the oldest pieces of evidence the answer left out.
    pub evidence_left_out: usize,
    /// Its newest notes, newest first.
    pub notes: Vec<ItemNote>,
    /// How many older notes the answer left out.
    pub notes_left_out: usize,
}

/// A hold of an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemHold {
    /// Its id, which lifting it names.
    pub id: HoldId,
    /// What it waits for: `kind` and that kind's fields.
    #[serde(flatten)]
    pub kind: HoldKind,
    /// What it says.
    pub text: String,
    /// When it was set.
    #[serde(with = "time::serde::rfc3339")]
    pub set_at: OffsetDateTime,
}

/// What the last check of an item's work came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemQa {
    /// The result.
    pub result: QaResult,
    /// The commit that was checked, when it was said.
    pub commit: Option<CommitSha>,
    /// What the check found.
    pub summary: String,
    /// What a person had to decide, when somebody had to.
    pub needs_person: Option<String>,
    /// The hold that waits for them, while it stands.
    pub hold: Option<HoldId>,
    /// Who told it.
    pub by: Handle,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// Whether it speaks of the work as it stands.
    pub standing: QaStanding,
}

/// A pull request of an item and its state: `open`, `merged` or `closed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemPullRequest {
    /// The pull request.
    pub pr: PrRef,
    /// Its state as last reported.
    pub state: String,
    /// The commit it was merged as, once the tracker said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_commit: Option<String>,
    /// The environments that commit reached, by name; empty when none did.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deployed_to: Vec<String>,
}

/// An item another one is part of, waits for or holds back, in short.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelatedItem {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// Its claim state.
    pub status: ItemStatus,
    /// Whether the outside tracker closed it.
    #[serde(default)]
    pub closed: bool,
}

/// How far the subtasks of an item got: the dropped ones are not counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubtaskCount {
    /// Those done, or closed by their tracker.
    pub done: usize,
    /// All of them but the dropped ones.
    pub of: usize,
}

/// A link between two items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemLink {
    /// The item it was recorded on.
    pub from: ItemId,
    /// The item it points to.
    pub to: ItemId,
    /// How they relate.
    pub kind: LinkKind,
    /// When it was recorded.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// What a branch of an item's claim changes, counted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemFootprint {
    /// The repository.
    pub repo: RepoId,
    /// The branch.
    pub branch: BranchName,
    /// How many paths it changes.
    pub path_count: usize,
    /// Whether the forge gave fewer paths than the branch changes.
    pub truncated: bool,
}

/// The start of a piece of evidence and its whole size.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemEvidence {
    /// Who gave it.
    pub by: Handle,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// Its first bytes.
    pub head: String,
    /// Its whole size in bytes.
    pub size: usize,
}

/// A note of an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemNote {
    /// Its id.
    pub id: NoteId,
    /// Who wrote it.
    pub author: Handle,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// What it says.
    pub text: String,
    /// Whether it is also posted on the item's issue in the tracker.
    pub published: bool,
    /// The tracker login it was written under, when its writer there is no member; its author is
    /// then the project's tracker reader.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracker_author: Option<String>,
    /// When its author last changed it.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub edited_at: Option<OffsetDateTime>,
    /// The reactions to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<ItemReaction>,
    /// The files attached to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<ItemFile>,
}
