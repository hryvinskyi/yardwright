//! What a member changes about a work item, with the answer to each change, and the history of the
//! changes.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::ids::{FileId, HoldId, ItemId, NoteId};
use yw_domain::item::{
    Environment, FieldChange, LinkKind, Priority, QaResult, Reaches, SendingKey, Severity, Stage,
    Title,
};
use yw_domain::label::LabelName;
use yw_domain::repo::RepoId;

use super::{DependencyChange, HistoryEvent, ItemHold, ItemLink, ItemQa};

/// `PATCH /v1/items/{id}`: the fields to change, and why. A field left `None` is not touched; a
/// listed field given as `Some(None)` loses its value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct EditRequest {
    /// The title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<Title>,
    /// The priority.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// The severity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<Option<Severity>>,
    /// The module.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<Option<String>>,
    /// The environment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<Option<String>>,
    /// The work type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_type: Option<Option<String>>,
    /// The summary; an empty one takes it away.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// The item it is part of; `Some(None)` takes it out of what it is part of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<Option<ItemId>>,
    /// The project's labels it gets.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub add_labels: BTreeSet<LabelName>,
    /// The labels it loses.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub remove_labels: BTreeSet<LabelName>,
    /// Why.
    pub reason: String,
}

/// An item's fields after an edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditedFields {
    /// Its local id.
    pub id: ItemId,
    /// Its title.
    pub title: Title,
    /// Its priority.
    pub priority: Priority,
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
    /// What it is about.
    pub summary: String,
    /// The item it is part of.
    #[serde(default)]
    pub parent: Option<ItemId>,
    /// Its labels.
    #[serde(default)]
    pub labels: BTreeSet<LabelName>,
}

/// The answer of `PATCH /v1/items/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edited {
    /// The item's fields now.
    pub item: EditedFields,
    /// Each field that changed, with its value before and after.
    pub changes: Vec<FieldChange>,
}

/// `POST /v1/items/{id}/move`: one place, and why.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct MoveRequest {
    /// Just before this item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<ItemId>,
    /// Just after this item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<ItemId>,
    /// Before every item.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub top: bool,
    /// After every item.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bottom: bool,
    /// Why.
    pub reason: String,
}

/// The answer of a move.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    /// The item.
    pub item: ItemId,
    /// Whether its place changed.
    pub moved: bool,
}

/// `POST /v1/items/{id}/holds`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HoldRequest {
    /// What it waits for.
    pub until: HoldUntil,
    /// What it says.
    pub text: String,
    /// The key of this sending: the same one sent again answers the hold it made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<SendingKey>,
}

impl HoldRequest {
    /// Whether the item is to wait until another is done, which is recorded as a dependency.
    pub(crate) fn is_dependency(&self) -> bool {
        match &self.until {
            HoldUntil::UntilItem { reaches, .. } => Reaches::parse(reaches) == Ok(Reaches::Done),
            HoldUntil::UntilCommit { .. } | HoldUntil::NeedsPerson {} => false,
        }
    }
}

/// What a hold asked for waits for, tagged by `kind`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HoldUntil {
    /// Another item reaching a point: `done` (a dependency), `merged` or
    /// `deployed:<environment>`.
    UntilItem {
        /// The item waited for.
        item: ItemId,
        /// How far its work gets.
        reaches: String,
    },
    /// A commit of a repository deployed to an environment.
    UntilCommit {
        /// The repository.
        repo: RepoId,
        /// The commit.
        commit: CommitSha,
        /// The environment.
        environment: Environment,
    },
    /// A person's decision.
    NeedsPerson {},
}

/// The answer of a hold: the hold, or the dependency waiting until another item is done means.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "recorded", rename_all = "snake_case")]
pub enum HoldRecorded {
    /// The item holds a hold.
    Hold {
        /// The hold.
        hold: ItemHold,
        /// Whether it was made before, under the key the request gave.
        existing: bool,
    },
    /// The item is blocked by the other.
    Dependency {
        /// The change of the work graph.
        dependency: Box<DependencyChange>,
    },
}

impl HoldRecorded {
    /// The same answer to a call that may have been sent twice: the hold is the one it made.
    pub(crate) fn by_this_call(self) -> Self {
        match self {
            Self::Hold { hold, .. } => Self::Hold {
                hold,
                existing: false,
            },
            Self::Dependency { .. } => self,
        }
    }
}

/// The answer of lifting a hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lifted {
    /// The item.
    pub item: ItemId,
    /// The hold lifted.
    pub hold: HoldId,
}

/// `POST /v1/items/{id}/notes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoteRequest {
    /// What it says.
    pub text: String,
    /// Whether it is also meant for the item's issue in the tracker.
    pub publish: bool,
    /// The files it shows, sent before as drafts of its author's.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileId>,
    /// The key of this sending: the same one sent again answers the note it made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<SendingKey>,
}

/// A note as its route answers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeNote {
    /// Its id.
    pub id: NoteId,
    /// When it was written.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// What it says.
    pub text: String,
    /// Whether it is also meant for the item's issue in the tracker.
    pub published: bool,
    /// When its author last changed it.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub edited_at: Option<OffsetDateTime>,
}

/// The answer of adding a note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Noted {
    /// The note.
    pub note: MadeNote,
    /// Whether it was made before, under the key the request gave.
    pub existing: bool,
}

/// `POST /v1/items/{id}/stage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StageRequest {
    /// The stage to move to.
    pub stage: Stage,
    /// Why.
    pub reason: String,
    /// Only from one of these stages; the item stays where it is otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only_from: Option<Vec<Stage>>,
}

/// The answer of a stage move; `from` and `to` are the same when the item stayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Staged {
    /// The item.
    pub item: ItemId,
    /// The stage it was at.
    pub from: Stage,
    /// The stage it is at.
    pub to: Stage,
}

/// `POST /v1/items/{id}/qa`: what a check of the item's work came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QaRequest {
    /// The result.
    pub result: QaResult,
    /// The commit that was checked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<CommitSha>,
    /// What the check found, in one line.
    pub summary: String,
    /// What a person has to decide, when somebody does: the item is held for them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_person: Option<String>,
}

/// The answer of recording a check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QaRecorded {
    /// The item.
    pub item: ItemId,
    /// Its outcome.
    pub outcome: ItemQa,
    /// Whether the item had this outcome already, so nothing was recorded.
    pub existing: bool,
}

/// The reason of a change that takes nothing else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReasonRequest {
    /// Why.
    pub reason: String,
}

/// The answer naming the item a change was made to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dropped {
    /// The item.
    pub item: ItemId,
}

/// `POST /v1/items/{id}/links`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LinkRequest {
    /// The item linked to.
    pub to: ItemId,
    /// How they relate.
    pub kind: LinkKind,
}

/// The answer of a link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Linked {
    /// The link.
    pub link: ItemLink,
    /// The item a `same` link dropped.
    pub dropped: Option<ItemId>,
    /// Whether the two were linked so already.
    pub existing: bool,
}

/// `DELETE /v1/items/{id}/links`: the link to take back, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnlinkRequest {
    /// The other item.
    pub to: ItemId,
    /// How they relate.
    pub kind: LinkKind,
    /// Why it is taken back.
    pub reason: String,
}

/// The answer of taking a link back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unlinked {
    /// Whether there was such a link.
    pub removed: bool,
}

/// A page of `GET /v1/items/{id}/history`, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct History {
    /// The events.
    pub events: Vec<HistoryEvent>,
    /// The cursor of the page of older events; `None` when there are none.
    pub next: Option<String>,
    /// Whether the page holds fewer events than were asked for, to fit its limit.
    pub shrunk: bool,
}
