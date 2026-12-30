//! What the events of an item's own history tell.

use serde::{Deserialize, Serialize};

use crate::commit::CommitSha;
use crate::ids::{FileId, HoldId, ItemId, MemberId, NoteId};
use crate::item::{
    ChangeReason, DropReason, EvidenceDigest, ExternalRef, FieldChange, FileName, HoldKind,
    HoldText, LiftReason, LinkKind, QaResult, QaSummary, Rank, Reaction, Stage, Title,
};
use crate::label::{LabelChange, LabelName};

/// A work item was created.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemCreated {
    /// Its local id.
    pub item: ItemId,
    /// Its reference in an outside tracker, when it has one.
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// Who created it.
    pub by: MemberId,
    /// Why an admin created it without asking about the open items similar to it; `None` when
    /// they were asked about, or when the creation asks about none. A creation stored before
    /// creations could skip the question reads as one that asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub similar_unchecked: Option<ChangeReason>,
    /// The item it was created as a part of. A creation stored before items had parts reads as one
    /// of an item on its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ItemId>,
}

/// A work item's facts changed. Carries the ids only; the item is read for what it says now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemUpdated {
    /// The item.
    pub item: ItemId,
    /// Who changed it, or with whose token yw read the change in the tracker.
    pub by: MemberId,
    /// Whether yw read the change in the tracker, so that no member made it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_tracker: bool,
}

/// A work item became blocked by another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyAdded {
    /// The item that waits.
    pub item: ItemId,
    /// The item it waits for.
    pub blocked_by: ItemId,
    /// Who recorded it.
    pub by: MemberId,
}

/// A work item stopped being blocked by another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyRemoved {
    /// The item that waited.
    pub item: ItemId,
    /// The item it waited for.
    pub blocked_by: ItemId,
    /// Who removed it.
    pub by: MemberId,
}

/// An item's fields changed. Carries each changed field's value before and after, so the history
/// reads without the item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemChanged {
    /// The item.
    pub item: ItemId,
    /// Who changed it.
    pub by: MemberId,
    /// Why.
    pub reason: ChangeReason,
    /// Each changed field, in a fixed field order.
    pub changes: Vec<FieldChange>,
}

/// An item moved in the queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemMoved {
    /// The item.
    pub item: ItemId,
    /// Who moved it.
    pub by: MemberId,
    /// Why.
    pub reason: ChangeReason,
    /// Its rank before.
    pub before: Rank,
    /// Its rank after.
    pub after: Rank,
}

/// A member held an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldSet {
    /// The item held.
    pub item: ItemId,
    /// The hold.
    pub hold: HoldId,
    /// What it waits for.
    pub kind: HoldKind,
    /// What it says.
    pub text: HoldText,
    /// Who set it.
    pub by: MemberId,
}

/// A hold on an item was lifted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldLifted {
    /// The item.
    pub item: ItemId,
    /// The hold.
    pub hold: HoldId,
    /// The member who lifted it; `None` when a fact met it.
    pub by: Option<MemberId>,
    /// Why: the member's reason, or the fact.
    pub reason: LiftReason,
}

/// A note was written on an item. Carries the ids only; the note is read for its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteAdded {
    /// The item.
    pub item: ItemId,
    /// The note.
    pub note: NoteId,
    /// Its author.
    pub by: MemberId,
    /// Whether it is also posted on the item's issue in the tracker.
    pub publish: bool,
    /// Whether its author only read it in the tracker, where someone who is no member wrote it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_tracker: bool,
}

/// A note and its author, who changed or deleted it. Carries the ids only: the note is read for
/// what it says now, and what it said before is kept nowhere.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthoredNote {
    /// The item.
    pub item: ItemId,
    /// The note.
    pub note: NoteId,
    /// Its author.
    pub by: MemberId,
}

/// A member reacted to a note, or took a reaction back. It is no part of the item's history: open
/// pages read the note again by it, and it is pruned with the rest of the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteReacted {
    /// The item the note is on.
    pub item: ItemId,
    /// The note.
    pub note: NoteId,
    /// Who reacted.
    pub by: MemberId,
    /// The reaction.
    pub reaction: Reaction,
    /// Whether it was given rather than taken back.
    pub given: bool,
}

/// A file of an item or of a note on it, and the member who attached or removed it. It is named
/// here as well, for whoever reads the history when the file is gone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandledFile {
    /// The item.
    pub item: ItemId,
    /// The file.
    pub file: FileId,
    /// Who attached or removed it.
    pub by: MemberId,
    /// What it is called.
    pub name: FileName,
}

/// A member linked one item to another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Linked {
    /// The item the link was recorded on.
    pub from: ItemId,
    /// The item it points to.
    pub to: ItemId,
    /// How they relate.
    pub kind: LinkKind,
    /// Who linked them.
    pub by: MemberId,
}

/// A member took a link between two items back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unlinked {
    /// The item the link was recorded on.
    pub from: ItemId,
    /// The item it pointed to.
    pub to: ItemId,
    /// How it related them.
    pub kind: LinkKind,
    /// Who took it back.
    pub by: MemberId,
    /// Why.
    pub reason: ChangeReason,
}

/// An item was dropped: by a member with a reason, or into the older item it is the same work
/// as.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemDropped {
    /// The item dropped.
    pub item: ItemId,
    /// Who dropped it.
    pub by: MemberId,
    /// The item it is the same work as, for a drop by a `same` link.
    pub into: Option<ItemId>,
    /// The member's reason, for a drop asked for on its own.
    pub reason: Option<DropReason>,
}

/// A claimed item's stage was moved: by a member, or to where the tracker's board shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageChanged {
    /// The item.
    pub item: ItemId,
    /// Who moved it, or with whose token yw read the board.
    pub by: MemberId,
    /// Why.
    pub reason: ChangeReason,
    /// The stage it was at.
    pub from: Stage,
    /// The stage it is at now.
    pub to: Stage,
    /// Whether yw took the stage from the tracker's board, so that no member moved it here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_tracker: bool,
}

/// Evidence was given on an item. Carries its digest; the evidence is read for its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceGiven {
    /// The item.
    pub item: ItemId,
    /// Who gave it.
    pub by: MemberId,
    /// The digest the evidence is known by.
    pub digest: EvidenceDigest,
    /// Automated checks recorded by a local run carry no tracker close authorization.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub run_checks: bool,
}

/// A member told what a check of an item's work came to. One event says all of it, the hold it put
/// on the item for a person and the one of the outcome before it that it lifted included.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QaTold {
    /// The item.
    pub item: ItemId,
    /// Who told it.
    pub by: MemberId,
    /// What the check came to.
    pub result: QaResult,
    /// The commit that was checked, when it was said.
    pub commit: Option<CommitSha>,
    /// What the check found.
    pub summary: QaSummary,
    /// What a person has to decide, when somebody does.
    pub needs_person: Option<HoldText>,
    /// The hold that was put on the item for it.
    pub hold: Option<HoldId>,
    /// The hold of the outcome before, which ended with it.
    pub lifted: Option<HoldId>,
}

/// A label of the project was made, renamed, recoloured or deleted. An item's own history says when
/// one was put on it or taken off by hand; what becomes of the label itself is said here alone, for all
/// the items that have it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelChanged {
    /// Who did it.
    pub by: MemberId,
    /// The label, by the name it has since; one that was deleted, by the name it had.
    pub label: LabelName,
    /// What became of it.
    pub change: LabelChange,
}

/// An item got an issue in the tracker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemPublished {
    /// The item.
    pub item: ItemId,
    /// The issue.
    pub reference: ExternalRef,
}
