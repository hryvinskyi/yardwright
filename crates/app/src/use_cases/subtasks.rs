//! How the items of a list belong together: what each is part of, and how far its own subtasks got.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_domain::ids::ItemId;
use yw_domain::item::{Subtask, SubtaskCount};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::Store;
use crate::records::ItemRecord;
use crate::work::Work;

/// What the items asked about are part of, and how far their subtasks got.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubtaskOverview {
    /// How far the subtasks of each item got; an item with none to count is not among them.
    pub counts: BTreeMap<ItemId, SubtaskCount>,
    /// The item each is part of, by the part's id; one that is part of nothing is not among them.
    pub parents: BTreeMap<ItemId, ItemRecord>,
}

/// Reads how items of the caller's project belong together, in one reading whatever their number.
pub struct Subtasks {
    store: Arc<dyn Store>,
}

impl Subtasks {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
        }
    }

    /// What `items` are part of, and how far their subtasks got.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        items: &BTreeSet<ItemId>,
    ) -> Result<SubtaskOverview, AppError> {
        let project = actor.project;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let mut parts: BTreeMap<ItemId, Vec<Subtask>> = BTreeMap::new();
        let mut part_of: BTreeMap<ItemId, ItemId> = BTreeMap::new();
        for part in work.subtasks(project).await? {
            if items.contains(&part.item) {
                part_of.insert(part.item, part.parent);
            }
            if items.contains(&part.parent) {
                parts.entry(part.parent).or_default().push(part);
            }
        }
        let named: BTreeMap<ItemId, ItemRecord> = work
            .items_of(project, &part_of.values().copied().collect())
            .await?
            .into_iter()
            .map(|item| (item.id, item))
            .collect();
        Ok(SubtaskOverview {
            counts: parts
                .iter()
                .filter_map(|(parent, parts)| Some((*parent, SubtaskCount::of(parts)?)))
                .collect(),
            parents: part_of
                .into_iter()
                .filter_map(|(part, parent)| Some((part, named.get(&parent)?.clone())))
                .collect(),
        })
    }
}
