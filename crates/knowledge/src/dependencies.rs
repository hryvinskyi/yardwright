//! What the use cases are built from.

use std::sync::Arc;

use async_lock::Semaphore;

use yw_app::ports::Clock;
use yw_app::use_cases::KnowledgeReader;
use yw_domain::ids::ProjectId;
use yw_note_index::{Index, IndexError};

use crate::error::KnowledgeError;
use crate::meanings::Meanings;
use crate::progress::Progress;

/// How many questions read the index at once. Each of them passes over every vector of a project.
const READS: usize = 4;

/// What the use cases are built from. Those that are built from clones of one share the index, and what they
/// know of it.
#[derive(Clone)]
pub struct Dependencies {
    pub(crate) reader: Arc<KnowledgeReader>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) index: Arc<Index>,
    pub(crate) meanings: Arc<dyn Meanings>,
    pub(crate) progress: Arc<Progress>,
    reads: Arc<Semaphore>,
}

impl Dependencies {
    /// Puts them together.
    pub fn new(app: &yw_app::Dependencies, index: Index, meanings: Arc<dyn Meanings>) -> Self {
        Self {
            reader: Arc::new(KnowledgeReader::new(app)),
            clock: app.clock.clone(),
            index: Arc::new(index),
            meanings,
            progress: Arc::default(),
            reads: Arc::new(Semaphore::new(READS)),
        }
    }

    /// What `work` finds in the index, once it is its turn. It keeps its turn until it is through, also when
    /// nobody waits for it any more.
    pub(crate) async fn read<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Index) -> Result<T, IndexError> + Send + 'static,
    ) -> Result<T, KnowledgeError> {
        let turn = self.reads.acquire_arc().await;
        let index = self.index.clone();
        let work = move || {
            let _turn = turn;
            work(&index)
        };
        Ok(self.reader.aside(work).await??)
    }

    /// What `work` does to the index. Only one task writes it.
    pub(crate) async fn write<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Index) -> Result<T, IndexError> + Send + 'static,
    ) -> Result<T, KnowledgeError> {
        let index = self.index.clone();
        Ok(self.reader.aside(move || work(&index)).await??)
    }
}

/// The shelf of a project.
pub(crate) fn shelf_of(project: ProjectId) -> String {
    project.to_string()
}
