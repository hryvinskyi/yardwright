//! The items an item is part of, is made of, waits for and holds back, as the page lists them.

use serde::Serialize;

use yw_app::records::ItemRecord;
use yw_app::use_cases::Blocker;
use yw_domain::dependency::{DependencySource, stops_blocking};
use yw_domain::ids::ItemId;
use yw_domain::item::ItemStatus;

use crate::ui::links::{LinkContext, TicketView};

/// An item another one relates to.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct RelatedRow {
    /// Its id.
    pub id: ItemId,
    /// The item as a ticket.
    pub ticket: TicketView,
    /// Its title.
    pub title: String,
    /// Where it stands, in words.
    pub state: &'static str,
    /// Whether nothing is left to do on it: nothing waits for it any more.
    pub finished: bool,
}

impl RelatedRow {
    /// The row of `item`.
    pub fn of(item: &ItemRecord, links: &LinkContext) -> Self {
        Self {
            id: item.id,
            ticket: TicketView::of(item.id, item.external_ref.as_ref(), links),
            title: item.title.as_str().to_owned(),
            state: state_words(item.status, item.closed),
            finished: stops_blocking(item.status, item.closed),
        }
    }
}

/// An item another one waits for.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct BlockerRow {
    /// The item.
    #[serde(flatten)]
    pub item: RelatedRow,
    /// Whether an importer reported that the other waits for it: it reports it again when somebody
    /// only takes it back here.
    pub imported: bool,
}

impl BlockerRow {
    /// The row of `blocker`.
    pub fn of(blocker: &Blocker, links: &LinkContext) -> Self {
        Self {
            item: RelatedRow::of(&blocker.item, links),
            imported: blocker.source == DependencySource::Imported,
        }
    }
}

/// Where an item stands, in words, `closed` saying that its tracker closed it.
fn state_words(status: ItemStatus, closed: bool) -> &'static str {
    match status {
        ItemStatus::Done => tr_of!("an item", "Done"),
        ItemStatus::Dropped => tr_of!("an item", "Dropped"),
        ItemStatus::Open | ItemStatus::Claimed if closed => tr!("Closed in the tracker"),
        ItemStatus::Claimed => tr_of!("a stage", "Claimed"),
        ItemStatus::Open => tr_of!("a stage", "Open"),
    }
}
