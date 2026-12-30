//! A work item as its aggregate holds it.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;

use yw_domain::ids::{ItemId, ProjectId};
use yw_domain::item::{ItemState, Stage};

use super::store::StoreResult;
use crate::records::KeptQa;

/// Work items as their aggregate holds them: the fields, rank, stage, holds and evidence of each.
#[async_trait]
pub trait ItemStateRows: Send {
    /// The item of this local id, with its holds in the order they were set and the digests of
    /// the evidence given on it.
    async fn item_state(
        &mut self,
        project: ProjectId,
        id: ItemId,
    ) -> StoreResult<Option<ItemState>>;
    /// Stores what `state` holds over the stored item of its id: its fields, status, rank and
    /// stage, what the last check of its work came to, and its holds — a hold it no longer holds goes,
    /// a new one is added, and one whose kind changed waits for what its kind now names. Its reference, repository, creation, tracker facts
    /// and evidence are left as they are.
    async fn save_item_state(&mut self, project: ProjectId, state: &ItemState) -> StoreResult<()>;
    /// The stage of the item of this id.
    async fn item_stage(&mut self, project: ProjectId, id: ItemId) -> StoreResult<Option<Stage>>;
    /// Sets the stage of an item.
    async fn set_item_stage(
        &mut self,
        project: ProjectId,
        id: ItemId,
        stage: Stage,
    ) -> StoreResult<()>;
    /// Marks that the item went back to work after its last check, when it had one.
    async fn mark_qa_went_back(&mut self, project: ProjectId, id: ItemId) -> StoreResult<()>;
    /// What the last check of each of these items came to, for those that had one, with the hold it
    /// left while that stands.
    async fn qa_outcomes_of(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<BTreeMap<ItemId, KeptQa>>;
}
