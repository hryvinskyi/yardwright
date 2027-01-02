//! The documents of the in-memory store that several people write into at the same time.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;

use yw_domain::ids::{DocumentId, MemberId, ProjectId, VersionId};

use super::MemoryTx;
use crate::ports::{LiveDocumentRows, StoreError, StoreResult};
use crate::records::{LiveDue, LiveEdit, LiveMark, LiveState};

/// Their states, and what was written since, by the project first.
#[derive(Debug, Clone, Default)]
pub(super) struct LiveDocumentsState {
    states: BTreeMap<(ProjectId, DocumentId), LiveState>,
    edits: BTreeMap<(ProjectId, DocumentId, u64), LiveEdit>,
}

impl LiveDocumentsState {
    /// The first kind of record that refers to something that is not there.
    pub(super) fn dangling(
        &self,
        has_document: impl Fn(ProjectId, DocumentId) -> bool,
        has_version: impl Fn(ProjectId, VersionId) -> bool,
        has_member: impl Fn(ProjectId, MemberId) -> bool,
    ) -> Option<&'static str> {
        let states_hold = self.states.iter().all(|((of, document), state)| {
            has_document(*of, *document) && has_version(*of, state.mark.through)
        });
        let edits_hold = self.edits.iter().all(|((of, document, _), edit)| {
            self.states.contains_key(&(*of, *document)) && has_member(*of, edit.by)
        });
        if !states_hold {
            Some("the state of a document that is written live")
        } else if !edits_hold {
            Some("what was written live")
        } else {
            None
        }
    }

    fn edits_of(
        &self,
        project: ProjectId,
        document: DocumentId,
    ) -> impl DoubleEndedIterator<Item = &LiveEdit> {
        let edits = (project, document, 0)..=(project, document, u64::MAX);
        self.edits.range(edits).map(|(_, edit)| edit)
    }

    fn documents(&self) -> BTreeSet<(ProjectId, DocumentId)> {
        let edits = self.edits.keys();
        edits
            .map(|(project, document, _)| (*project, *document))
            .collect()
    }

    fn is_due(&self, project: ProjectId, document: DocumentId, due: LiveDue) -> bool {
        let edits: Vec<_> = self.edits_of(project, document).collect();
        let bytes: usize = edits.iter().map(|edit| edit.change.len()).sum();
        edits.iter().all(|edit| edit.at <= due.quiet_since)
            || edits.iter().any(|edit| edit.at <= due.begun_by)
            || edits.len() as u64 > due.more_than
            || bytes as u64 > due.longer_than
    }
}

#[async_trait]
impl LiveDocumentRows for MemoryTx {
    async fn live_mark(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Option<LiveMark>> {
        let state = self.work.live.states.get(&(project, document));
        Ok(state.map(|state| state.mark))
    }

    async fn live_state(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Option<LiveState>> {
        Ok(self.work.live.states.get(&(project, document)).cloned())
    }

    async fn put_live_state(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        state: &LiveState,
    ) -> StoreResult<()> {
        let states = &mut self.work.live.states;
        states.insert((project, document), state.clone());
        Ok(())
    }

    async fn live_edits(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Vec<LiveEdit>> {
        let edits = self.work.live.edits_of(project, document);
        Ok(edits.cloned().collect())
    }

    async fn last_live_edit(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Option<u64>> {
        let mut edits = self.work.live.edits_of(project, document);
        Ok(edits.next_back().map(|edit| edit.number))
    }

    async fn insert_live_edit(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        edit: LiveEdit,
    ) -> StoreResult<()> {
        let key = (project, document, edit.number);
        if self.work.live.edits.contains_key(&key) {
            return Err(StoreError::Duplicate);
        }
        self.work.live.edits.insert(key, edit);
        Ok(())
    }

    async fn delete_live_state(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<()> {
        self.delete_live_edits(project, document, u64::MAX).await?;
        self.work.live.states.remove(&(project, document));
        Ok(())
    }

    async fn delete_live_edits(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        through: u64,
    ) -> StoreResult<()> {
        let edits = &mut self.work.live.edits;
        edits.retain(|(of, within, number), _| {
            (*of, *within) != (project, document) || *number > through
        });
        Ok(())
    }

    async fn documents_written_live(&mut self, project: ProjectId) -> StoreResult<Vec<DocumentId>> {
        let documents = self.work.live.documents().into_iter();
        Ok(documents
            .filter(|(of, _)| *of == project)
            .map(|(_, document)| document)
            .collect())
    }

    async fn live_documents_due(
        &mut self,
        due: LiveDue,
    ) -> StoreResult<Vec<(ProjectId, DocumentId)>> {
        let documents = self.work.live.documents().into_iter();
        Ok(documents
            .filter(|(project, document)| {
                !self.work.is_closed(*project) && self.work.live.is_due(*project, *document, due)
            })
            .collect())
    }
}
