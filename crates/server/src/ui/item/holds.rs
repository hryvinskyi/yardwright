//! The holds of an item as the page lists them. Each kind of hold words what it waits for itself,
//! behind one trait, so a new kind is a new implementation and not a branch here.

use serde::Serialize;
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::ids::{HoldId, ItemId};
use yw_domain::item::{Hold, HoldKind, ItemMilestone, NeedsPerson, UntilCommit, UntilItem};

use crate::ui::links::{LinkContext, LinkedText, TicketView};
use crate::ui::moments::{Moment, moment};

/// How many characters of a commit the page names it by.
const SHORT_COMMIT: usize = 7;

/// A hold of the item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(in crate::ui) struct HoldRow {
    /// Its id, which lifting it names.
    pub id: HoldId,
    /// Whether it waits for a person, who alone lifts it.
    pub needs_person: bool,
    /// What it waits for.
    pub wait: Wait,
    /// What its writer said.
    pub text: LinkedText,
    /// When it was set.
    pub set: Moment,
}

/// What a hold waits for, in words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(in crate::ui) struct Wait {
    /// The kind of wait, as a heading.
    pub label: String,
    /// The item waited for, when it waits for one.
    pub item: Option<TicketView>,
    /// What else there is to say about it.
    pub detail: Option<String>,
}

/// A kind of hold that says what it waits for.
trait Waiting {
    /// The words for the wait.
    fn wait(&self, links: &LinkContext) -> Wait;

    /// The item the hold waits for, when it waits for one.
    fn waits_on(&self) -> Option<ItemId> {
        None
    }

    /// Whether it waits for a person, who alone lifts it.
    fn needs_person(&self) -> bool {
        false
    }
}

impl Waiting for UntilItem {
    fn wait(&self, links: &LinkContext) -> Wait {
        let label = match &self.reaches {
            ItemMilestone::Merged => "Until another item is merged".to_owned(),
            ItemMilestone::Deployed(environment) => {
                format!("Until another item is deployed to {environment}")
            }
        };
        Wait {
            label,
            item: Some(TicketView::of_item(self.item, links)),
            detail: None,
        }
    }

    fn waits_on(&self) -> Option<ItemId> {
        Some(self.item)
    }
}

impl Waiting for UntilCommit {
    fn wait(&self, _: &LinkContext) -> Wait {
        Wait {
            label: format!("Until a commit is deployed to {}", self.environment),
            item: None,
            detail: Some(format!("{} of {}", short(&self.commit), self.repo)),
        }
    }
}

impl Waiting for NeedsPerson {
    fn wait(&self, _: &LinkContext) -> Wait {
        Wait {
            label: "Needs a person".to_owned(),
            item: None,
            detail: Some("Only a member lifts it.".to_owned()),
        }
    }

    fn needs_person(&self) -> bool {
        true
    }
}

/// The kind's own words.
fn waiting(kind: &HoldKind) -> &dyn Waiting {
    match kind {
        HoldKind::UntilItem(kind) => kind,
        HoldKind::UntilCommit(kind) => kind,
        HoldKind::NeedsPerson(kind) => kind,
    }
}

/// The first characters of a commit's name.
pub(super) fn short(commit: &CommitSha) -> String {
    commit.as_str().chars().take(SHORT_COMMIT).collect()
}

/// The item a hold waits for, when it waits for one.
pub(super) fn waits_on(hold: &Hold) -> Option<ItemId> {
    waiting(&hold.kind).waits_on()
}

/// Whether the hold waits for a person.
pub(in crate::ui) fn needs_person(hold: &Hold) -> bool {
    waiting(&hold.kind).needs_person()
}

impl HoldRow {
    /// The row of `hold`, seen at `now`.
    pub fn of(hold: &Hold, links: &LinkContext, now: OffsetDateTime) -> Self {
        Self {
            id: hold.id,
            needs_person: needs_person(hold),
            wait: waiting(&hold.kind).wait(links),
            text: LinkedText::of(hold.text.as_str(), None, links),
            set: moment(hold.set_at, now),
        }
    }
}
