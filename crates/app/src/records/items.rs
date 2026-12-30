//! Work items, and what is kept beside one: its checks, its evidence, its labels and its times.

use std::collections::BTreeSet;

use time::OffsetDateTime;

use yw_domain::area::QualifiedArea;
use yw_domain::ids::{ItemId, MemberId};
use yw_domain::import::KnownItem;
use yw_domain::item::{
    ClaimOpening, Evidence, EvidenceDigest, ExternalRef, Hold, ItemMeta, ItemRepository, ItemShut,
    ItemStatus, Priority, QaOutcome, Rank, SourceId, SourceStatus, Title, claim_opening,
};
use yw_domain::label::Label;
use yw_domain::member::ExternalLogin;
use yw_domain::ready::Candidate;
use yw_domain::settings::TrackerSettings;

/// A label of a project, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptLabel {
    /// The label.
    pub label: Label,
    /// How many items have it, whatever stage they are at.
    pub items: u64,
}

/// Items told apart by whether their reference names an issue of a repository the project
/// tracks: one that starts with one of `prefixes`, compared as written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublishedFilter {
    /// Only items whose reference starts with one of the prefixes (`true`), or only the others,
    /// items with no reference among them (`false`).
    pub published: bool,
    /// The text every reference to an issue of a tracked repository starts with
    /// (`gh:acme/widgets#`).
    pub prefixes: BTreeSet<String>,
}

/// What the last check of an item came to, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptQa {
    /// The outcome.
    pub outcome: QaOutcome,
    /// The hold it put on the item for a person, while it stands.
    pub waits: Option<Hold>,
}

/// Evidence given on an item, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GivenEvidence {
    /// The item.
    pub item: ItemId,
    /// Who gave it.
    pub by: MemberId,
    /// When.
    pub at: OffsetDateTime,
    /// What it says.
    pub text: Evidence,
    /// The digest it is known by: the same text given again is the same evidence.
    pub digest: EvidenceDigest,
}

/// A work item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemRecord {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker; unique within the project.
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// Where it stands.
    pub status: ItemStatus,
    /// The repository it belongs to, as its reference said when it was created.
    pub repository: ItemRepository,
    /// The areas the work will probably touch.
    pub areas_hint: BTreeSet<QualifiedArea>,
    /// How soon it should be done.
    pub priority: Priority,
    /// The outside tracker's own state of it.
    pub source_status: Option<SourceStatus>,
    /// Whether the outside tracker closed it.
    pub closed: bool,
    /// The source an importer listed it from.
    pub source: Option<SourceId>,
    /// Who created it.
    pub created_by: MemberId,
    /// The login its issue was opened under on the tracker, when it was made from an issue that
    /// someone who is no member opened: it is then created by the tracker's reader.
    pub tracker_author: Option<ExternalLogin>,
    /// When it was created.
    pub created_at: OffsetDateTime,
}

impl ItemRecord {
    /// A new open item with only a title: no hint, the default priority, no tracker state, listed
    /// by no source.
    pub fn new(
        id: ItemId,
        external_ref: Option<ExternalRef>,
        title: Title,
        repository: ItemRepository,
        created_by: MemberId,
        created_at: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            external_ref,
            title,
            status: ItemStatus::Open,
            repository,
            areas_hint: BTreeSet::new(),
            priority: Priority::default(),
            source_status: None,
            closed: false,
            source: None,
            created_by,
            tracker_author: None,
            created_at,
        }
    }

    /// Whether the item is done or dropped.
    pub fn is_closed(&self) -> bool {
        matches!(self.status, ItemStatus::Done | ItemStatus::Dropped)
    }

    /// How a claim may be made on the item, given where it stands and what its tracker says. A
    /// tracker reports the item's state when an importer lists it, or when its reference names an
    /// issue of a repository `tracker` reads, whoever opened that issue.
    ///
    /// # Errors
    /// [`ItemShut`] when the item is done or dropped and no tracker has it open.
    pub fn claim_opening(
        &self,
        tracker: Option<&TrackerSettings>,
    ) -> Result<ClaimOpening, ItemShut> {
        let read = tracker.is_some_and(|tracker| {
            tracker
                .publication(self.external_ref.as_ref())
                .issue()
                .is_some()
        });
        claim_opening(self.status, self.source.is_some() || read, self.closed)
    }

    /// The facts an importer supplies about the item.
    pub fn meta(&self) -> ItemMeta {
        ItemMeta {
            title: self.title.clone(),
            areas_hint: self.areas_hint.clone(),
            priority: self.priority,
            source_status: self.source_status.clone(),
            closed: self.closed,
        }
    }

    /// Replaces the facts an importer supplies about the item.
    pub fn set_meta(&mut self, meta: ItemMeta) {
        self.title = meta.title;
        self.areas_hint = meta.areas_hint;
        self.priority = meta.priority;
        self.source_status = meta.source_status;
        self.closed = meta.closed;
    }

    /// The item as an import compares it.
    pub fn known(&self) -> KnownItem {
        KnownItem {
            id: self.id,
            reference: self.external_ref.clone(),
            status: self.status,
            repository: self.repository.clone(),
            meta: self.meta(),
            source: self.source.clone(),
        }
    }

    /// The item as the ready list weighs it, at its place in the queue and with its holds.
    pub fn candidate<'a>(&'a self, rank: &'a Rank, holds: &'a [Hold]) -> Candidate<'a> {
        Candidate {
            id: self.id,
            status: self.status,
            closed: self.closed,
            priority: self.priority,
            areas_hint: &self.areas_hint,
            created_at: self.created_at,
            rank,
            holds,
        }
    }
}

/// Which items to list. Every filter given must match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemFilter {
    /// Only items with this status.
    pub status: Option<ItemStatus>,
    /// Only items this member holds a claim on, live or stale.
    pub holder: Option<MemberId>,
    /// Only the item with this reference.
    pub external_ref: Option<ExternalRef>,
}

/// The last times the history of an item tells of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemTimes {
    /// When something of it last changed.
    pub changed_at: OffsetDateTime,
    /// When it was last completed, also when somebody opened it again since.
    pub completed_at: Option<OffsetDateTime>,
}

/// An item completed, as the log records it: the item, the member who held it, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionRecord {
    /// The item.
    pub item: ItemId,
    /// The member whose claim completed it.
    pub member: MemberId,
    /// When.
    pub at: OffsetDateTime,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done_item(reference: &str) -> ItemRecord {
        let mut item = ItemRecord::new(
            ItemId(4),
            Some(ExternalRef::parse(reference).unwrap()),
            Title::parse("Refund rounding").unwrap(),
            ItemRepository::Unnamed,
            MemberId(11),
            OffsetDateTime::UNIX_EPOCH,
        );
        item.status = ItemStatus::Done;
        item
    }

    #[test]
    fn a_done_item_comes_back_only_when_a_repository_the_tracker_reads_holds_its_open_issue() {
        let document: yw_domain::settings::SettingsDocument = serde_json::from_str(
            r#"{
                "repos": [{"id": "widgets", "remote": "https://github.com/acme/widgets"}],
                "tracker": {"kind": "github",
                            "board": {"owner": "acme", "number": 3, "owner_type": "organization"},
                            "repos": ["acme/widgets"], "default_repo": "acme/widgets",
                            "reader": "alice"}
            }"#,
        )
        .unwrap();
        let settings = yw_domain::settings::ProjectSettings::parse(
            &document,
            &yw_domain::hot_rule::HotRuleRegistry::standard(),
        )
        .unwrap();
        let tracker = settings.tracker();
        let shut = Err(ItemShut {
            status: ItemStatus::Done,
        });
        let rows = [
            ("gh:acme/widgets#7", tracker, Ok(ClaimOpening::Reopens)),
            ("gh:acme/gadgets#7", tracker, shut),
            ("gh:acme/widgets#7", None, shut),
        ];
        for (reference, tracker, expected) in rows {
            assert_eq!(
                done_item(reference).claim_opening(tracker),
                expected,
                "{reference}, tracker {}",
                tracker.is_some()
            );
        }
        let mut closed = done_item("gh:acme/widgets#7");
        closed.closed = true;
        assert_eq!(closed.claim_opening(tracker), shut);
    }
}
