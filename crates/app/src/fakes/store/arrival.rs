//! The in-memory store as one a project comes to: a transaction that also sees the store the
//! project was exported from.

use async_trait::async_trait;

use yw_domain::ids::ProjectId;
use yw_domain::project::ProjectSlug;

use super::{MemoryStore, MemoryTx, State};
use crate::ports::{ArrivalTx, StoreError, StoreResult};

/// The project being imported, and every record of the store it comes from.
pub(super) struct Arriving {
    from: State,
    project: ProjectId,
}

impl MemoryStore {
    /// Opens a writing transaction that also sees `project` as `from` holds it now.
    pub(in crate::fakes) async fn begin_arrival(
        &self,
        from: &MemoryStore,
        project: ProjectId,
    ) -> Box<dyn ArrivalTx> {
        let arriving = Arriving {
            from: from.state.lock().await.clone(),
            project,
        };
        let guard = self.state.lock_arc().await;
        let work = guard.clone();
        Box::new(self.transaction(Some(guard), work, Some(arriving)))
    }
}

fn nothing_arrives() -> StoreError {
    StoreError::Backend(Box::new(std::io::Error::other(
        "this transaction sees no export",
    )))
}

/// Copies what an import reads back: the members, their yw tokens, the items, and the members'
/// tracker tokens. That every other record moves too is proven of the adapter that keeps files.
#[async_trait]
impl ArrivalTx for MemoryTx {
    async fn already_here(&mut self) -> StoreResult<Option<ProjectSlug>> {
        let arriving = self.arriving.as_ref().ok_or_else(nothing_arrives)?;
        Ok(arriving
            .from
            .tokens
            .iter()
            .filter(|(_, token)| token.project == arriving.project)
            .find_map(|(hash, _)| self.work.tokens.get(hash))
            .and_then(|here| self.work.projects.get(&here.project))
            .map(|project| project.slug.clone()))
    }

    async fn copy_rows(&mut self, into: ProjectId) -> StoreResult<()> {
        let Arriving { from, project } = self.arriving.as_ref().ok_or_else(nothing_arrives)?;
        let left = *project;
        for ((_, id), member) in from.members.iter().filter(|((p, _), _)| *p == left) {
            self.work.members.insert((into, *id), member.clone());
        }
        for (hash, token) in from.tokens.iter().filter(|(_, t)| t.project == left) {
            let mut token = token.clone();
            token.project = into;
            token.record.again_key = None;
            if self.work.tokens.insert(hash.clone(), token).is_some() {
                return Err(StoreError::Duplicate);
            }
        }
        for ((_, id), item) in from.items.iter().filter(|((p, _), _)| *p == left) {
            self.work.items.insert((into, *id), item.clone());
        }
        for ((_, id), parts) in from.item_parts.iter().filter(|((p, _), _)| *p == left) {
            self.work.item_parts.insert((into, *id), parts.clone());
        }
        self.work
            .tracker_tokens
            .copy_from(&from.tracker_tokens, left, into);
        Ok(())
    }
}
