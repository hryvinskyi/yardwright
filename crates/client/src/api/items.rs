//! The work items: how they are listed, found and created, how they depend on one another, and how one
//! is published in the tracker.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::area::QualifiedArea;
use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::item::{
    ExternalRef, ItemStatus, Priority, Severity, SimilarAnswer, SourceId, SourceStatus, Stage,
    Title,
};
use yw_domain::label::{LabelFilter, LabelName};
use yw_domain::repo::{RemoteUrl, RepoId};

use super::{ItemPullRequest, PageRequest};

/// A work item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// Where it stands.
    pub status: ItemStatus,
    /// The repository of the project it belongs to.
    pub repo: Option<RepoId>,
    /// The repository its reference names when the project does not list it.
    pub unlisted_remote: Option<RemoteUrl>,
    /// How soon it should be done: 0 to 4, lower is sooner.
    #[serde(default)]
    pub priority: Priority,
    /// The areas the work will probably touch.
    #[serde(default)]
    pub areas_hint: BTreeSet<QualifiedArea>,
    /// The outside tracker's own state of it.
    #[serde(default)]
    pub source_status: Option<SourceStatus>,
    /// Whether the outside tracker closed it.
    #[serde(default)]
    pub closed: bool,
    /// The importer's source that lists it.
    #[serde(default)]
    pub source: Option<SourceId>,
    /// Who created it.
    pub created_by: Handle,
    /// The tracker login its issue was opened under, when it was made from an issue someone who
    /// is no member opened; its creator is then the project's tracker reader.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracker_author: Option<String>,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// An item another answer mentions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemName {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// The tracker's page for it.
    #[serde(default)]
    pub link: Option<String>,
}

impl ItemName {
    /// How the item is named to a person: its reference, or `#<id>` for a local item.
    pub fn label(&self) -> String {
        self.external_ref
            .as_ref()
            .map_or_else(|| format!("#{}", self.id), ToString::to_string)
    }
}

/// An item of the ready list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadyItem {
    /// The item.
    pub item: Item,
    /// The tracker's page for it.
    #[serde(default)]
    pub link: Option<String>,
    /// The member whose claim on it went stale.
    #[serde(default)]
    pub stale_holder: Option<Handle>,
}

/// Why an open item is not ready, tagged by `reason`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum NotReady {
    /// A member's live claim holds it.
    Claimed {
        /// The holder.
        holder: Handle,
    },
    /// It is held until something happens or someone decides.
    Held {
        /// What each hold says, in the order they were set.
        holds: Vec<String>,
    },
    /// Items it waits for are neither done nor closed.
    BlockedBy {
        /// Those items.
        items: Vec<ItemName>,
    },
    /// An area of its hint is held by another member's live claim.
    AreaHeld {
        /// The area.
        area: QualifiedArea,
        /// The holder.
        holder: Handle,
        /// The holder's item.
        item: ItemName,
    },
    /// A reason this client does not know yet.
    #[serde(other)]
    Other,
}

/// An open item left out of the ready list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExcludedItem {
    /// The item.
    pub item: Item,
    /// The tracker's page for it.
    #[serde(default)]
    pub link: Option<String>,
    /// Why it is not ready.
    pub reasons: Vec<NotReady>,
}

/// `GET /v1/ready`: a page of the ready list and the open items left out of it among its items.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadyList {
    /// The items the caller can pick up, soonest first.
    pub ready: Vec<ReadyItem>,
    /// The open items that are not ready.
    pub excluded: Vec<ExcludedItem>,
    /// How many of the last open items that are not ready the page left out to fit its limit.
    #[serde(default)]
    pub excluded_left_out: usize,
    /// The cursor of the next page; `None` on the last one.
    #[serde(default)]
    pub next: Option<String>,
    /// Whether the page holds fewer ready items than were asked for, to fit its limit.
    #[serde(default)]
    pub shrunk: bool,
}

/// `POST /v1/items/{id}/dependencies`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AddDependency {
    /// The item it waits for.
    pub blocked_by: ItemId,
}

/// The answer of adding or removing a dependency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyChange {
    /// The item that waits.
    pub item: Item,
    /// The item it waits for.
    pub blocked_by: Item,
    /// Whether the call changed the work graph.
    pub changed: bool,
}

/// The filters of `GET /v1/items`; every one given must match.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ItemFilter {
    /// Only items in this state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ItemStatus>,
    /// Only items this member holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holder: Option<Handle>,
    /// Only the item with this reference.
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub external_ref: Option<ExternalRef>,
}

/// `GET /v1/items`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Items {
    /// The items.
    pub items: Vec<Item>,
}

/// The filters and the page of `GET /v1/items` read page by page; every filter given must match.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ItemsQuery {
    /// Only items in this claim state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ItemStatus>,
    /// Only items at one of these stages, comma-separated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    /// Only items this member holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holder: Option<Handle>,
    /// Only items whose issue is published in the project's tracker (`true`), or only the others.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published: Option<bool>,
    /// Only items that are part of this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<ItemId>,
    /// Only items with one of these labels, or with none.
    #[serde(rename = "label", skip_serializing_if = "Option::is_none")]
    pub labels: Option<LabelFilter>,
    /// The page.
    #[serde(flatten)]
    pub page: PageRequest,
}

/// An item as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedItem {
    /// The item.
    #[serde(flatten)]
    pub item: Item,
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
    /// What each of its holds says.
    pub holds: Vec<String>,
    /// The tracker's page for it.
    pub link: Option<String>,
    /// The item it is part of.
    #[serde(default)]
    pub parent: Option<ItemId>,
    /// Its labels.
    #[serde(default)]
    pub labels: BTreeSet<LabelName>,
}

/// A page of `GET /v1/items`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemsPage {
    /// The items, in queue order.
    pub items: Vec<ListedItem>,
    /// The cursor of the next page; `None` on the last one.
    pub next: Option<String>,
    /// Whether the page holds fewer items than were asked for, to fit its limit.
    pub shrunk: bool,
}

/// `POST /v1/items`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewItem {
    /// Its reference; a local item has none.
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// What it is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// How severe the problem is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    /// Its module, one the project's settings list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    /// Where its symptom was reported, one the project's settings list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// The kind of work it is, one the project's settings list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_type: Option<String>,
    /// How soon it should be done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// The listed repository it belongs to: an id (`api`) or a remote's path (`acme/api`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// The item it is part of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<ItemId>,
    /// The project's labels it has from the start.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub labels: BTreeSet<LabelName>,
    /// Whether to publish it in the tracker at once.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub publish: bool,
    /// How it relates to each open item found similar to it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<SimilarAnswerRequest>,
}

impl NewItem {
    /// An item with this reference and title and nothing else said of it.
    pub fn new(external_ref: Option<ExternalRef>, title: Title) -> Self {
        Self {
            external_ref,
            title,
            summary: None,
            severity: None,
            module: None,
            environment: None,
            work_type: None,
            priority: None,
            repo: None,
            parent: None,
            labels: BTreeSet::new(),
            publish: false,
            answers: Vec::new(),
        }
    }
}

/// How a new item relates to one open item found similar to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SimilarAnswerRequest {
    /// The open item.
    pub item: ItemId,
    /// `same`, `follow_up`, `sibling`, `twin` or `differs`.
    pub kind: SimilarAnswer,
}

/// What a creation did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreateOutcome {
    /// It created the item.
    Created,
    /// Its reference already named an item, which it answers.
    Existing,
    /// An open item was answered the same work; it answers that item and created nothing.
    Same,
}

/// `POST /v1/items`'s answer: the item, and whether this call created it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatedItem {
    /// The item.
    pub item: Item,
    /// `false` when the reference already named it.
    pub created: bool,
    /// What the creation did; absent from a server that does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<CreateOutcome>,
    /// The item it is part of. One that was found keeps what it was part of, whatever was asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ItemId>,
    /// Its labels. One that was found keeps those it had, whatever was asked.
    #[serde(default)]
    pub labels: BTreeSet<LabelName>,
    /// The issue the creation published the item in, or pending; absent when it published none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<Issue>,
}

impl CreatedItem {
    /// The same answer to a call that may have been sent twice: the item is the one it created, unless
    /// it was answered the same work.
    pub(crate) fn by_this_call(self) -> Self {
        if self.outcome == Some(CreateOutcome::Same) {
            return self;
        }
        Self {
            created: true,
            outcome: self.outcome.map(|_| CreateOutcome::Created),
            ..self
        }
    }
}

/// An item's issue in the project's tracker, as an answer names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Issue {
    /// The issue.
    Opened {
        /// Its reference, which the item carries.
        #[serde(rename = "ref")]
        reference: ExternalRef,
        /// Its number.
        #[serde(default)]
        number: Option<u64>,
    },
    /// Its opening is under way; the issue follows.
    Pending(IssuePending),
}

/// The word an issue under way is answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssuePending {
    /// `pending`.
    Pending,
}

/// What publishing an item did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PublishOutcome {
    /// It opened the item's issue.
    Opened,
    /// The item had its issue.
    Existing,
    /// Another request opens it; it follows.
    Pending,
}

/// `POST /v1/items/{id}/publish`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Published {
    /// The item as it is now.
    pub item: Item,
    /// Its issue.
    pub issue: Issue,
    /// What publishing it did.
    pub outcome: PublishOutcome,
}

/// An open item similar to a new one, which a creation waits for an answer about, or an item a
/// search found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundItem {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// What it is about; empty for nothing.
    #[serde(default)]
    pub summary: String,
    /// Where it stands.
    pub status: ItemStatus,
    /// How far its work got.
    pub stage: Stage,
}

/// `GET /v1/search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchRequest {
    /// The words to look for.
    pub q: String,
    /// How many items to answer, 1 to 10.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

/// `GET /v1/search`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchFound {
    /// The items found, best match first.
    pub items: Vec<FoundItem>,
    /// `on` when they were matched by meaning as well as by words, `off` when the server has no
    /// model.
    pub meaning: String,
    /// Whether the answer holds fewer items than were found, to fit its limit.
    #[serde(default)]
    pub shrunk: bool,
}

/// A closed item similar to a claimed one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimilarClosed {
    /// The item.
    pub item: ItemName,
    /// The pull requests its work was reported in.
    #[serde(default)]
    pub pull_requests: Vec<ItemPullRequest>,
}
