//! The news of the items a member follows.

use serde::{Deserialize, Serialize};

use yw_domain::handle::Handle;
use yw_domain::ids::EventId;

use super::{HistoryEvent, ItemName};

/// The answer of following an item, or no longer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Following {
    /// Whether the member follows it now.
    pub following: bool,
}

/// `GET /v1/news`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct News {
    /// The news, newest first.
    pub news: Vec<NewsEntry>,
    /// The newest event of the project when the list was read; `None` when there is none.
    pub through: Option<EventId>,
    /// Whether there is older news than these.
    pub more: bool,
}

/// What somebody else did to an item the member follows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsEntry {
    /// What happened.
    pub event: HistoryEvent,
    /// Who did it; `None` for what a merge, the tracker or yw itself did.
    pub by: Option<Handle>,
    /// The item the member follows.
    pub item: ItemName,
    /// The other item the event names, when it names one.
    pub other: Option<ItemName>,
    /// Whether the member read it.
    pub read: bool,
}
