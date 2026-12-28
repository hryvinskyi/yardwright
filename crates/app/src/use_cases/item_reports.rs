//! What the card of an item shows besides the item: when it last changed, its pull requests and its
//! labels.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use time::OffsetDateTime;
use yw_domain::ids::ItemId;
use yw_domain::label::LabelName;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::item_facts::{ReportedPr, foremost_first};
use crate::ports::Store;
use crate::work::Work;

/// What there is to say of an item in a list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemReport {
    /// When it last changed, as its history tells it; `None` for an item whose history is empty.
    pub changed: Option<OffsetDateTime>,
    /// Its pull requests, the one its work stands in first.
    pub pull_requests: Vec<ReportedPr>,
    /// Its labels.
    pub labels: BTreeSet<LabelName>,
}

/// Reads what there is to say of items of the caller's project, in one reading whatever their number.
pub struct ItemReports {
    store: Arc<dyn Store>,
}

impl ItemReports {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
        }
    }

    /// What there is to say of each of `items`; one with nothing to say is not in the answer.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub async fn on_items(
        &self,
        actor: &Actor,
        items: &BTreeSet<ItemId>,
    ) -> Result<BTreeMap<ItemId, ItemReport>, AppError> {
        let project = actor.project;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let mut reports: BTreeMap<ItemId, ItemReport> = BTreeMap::new();
        for (item, at) in work.last_changes_of(project, items).await? {
            reports.entry(item).or_default().changed = Some(at);
        }
        for (item, pulls) in work.pull_requests_of(project, items).await? {
            reports.entry(item).or_default().pull_requests = foremost_first(pulls);
        }
        for (item, labels) in work.labels_of(project, items).await? {
            reports.entry(item).or_default().labels = labels;
        }
        Ok(reports)
    }
}
