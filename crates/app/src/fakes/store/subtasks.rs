//! The items that are part of another, of the in-memory store.

use async_trait::async_trait;

use yw_domain::ids::ProjectId;
use yw_domain::item::Subtask;

use super::MemoryTx;
use crate::ports::{StoreResult, SubtaskRows};

#[async_trait]
impl SubtaskRows for MemoryTx {
    async fn subtasks(&mut self, project: ProjectId) -> StoreResult<Vec<Subtask>> {
        let mut found: Vec<_> = self
            .work
            .item_parts
            .iter()
            .filter(|((of, _), _)| *of == project)
            .filter_map(|((_, id), parts)| {
                let item = self.work.items.get(&(project, *id))?;
                let subtask = Subtask {
                    item: *id,
                    parent: parts.parent?,
                    status: item.status,
                    closed: item.closed,
                };
                Some((parts.rank.clone(), subtask))
            })
            .collect();
        found.sort_by(|(rank, one), (other_rank, other)| {
            (rank, one.item).cmp(&(other_rank, other.item))
        });
        Ok(found.into_iter().map(|(_, subtask)| subtask).collect())
    }
}
