//! The documents into which several people write at the same time, and the joint text that they write.

use async_trait::async_trait;

use yw_domain::ids::{DocumentId, ProjectId};

use super::store::StoreResult;
use crate::records::{LiveDue, LiveEdit, LiveMark, LiveState};

/// What is kept of documents that somebody had open to write into them, and what was written since their last
/// version.
#[async_trait]
pub trait LiveDocumentRows: Send {
    /// Where what is kept of a document stands; `None` for one that nobody has had open.
    async fn live_mark(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Option<LiveMark>>;
    /// The same with the state.
    async fn live_state(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Option<LiveState>>;
    /// Stores the state, in place of the one that is there.
    async fn put_live_state(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        state: &LiveState,
    ) -> StoreResult<()>;
    /// What was written and is in no version yet, in the order of the numbers.
    async fn live_edits(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Vec<LiveEdit>>;
    /// The number of the last one of these; `None` when there are none.
    async fn last_live_edit(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Option<u64>>;
    /// Stores one more.
    async fn insert_live_edit(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        edit: LiveEdit,
    ) -> StoreResult<()>;
    /// Forgets that anybody had the document open: what is kept of it goes, with the edits.
    async fn delete_live_state(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<()>;
    /// Deletes those up to this number, which are in the state now.
    async fn delete_live_edits(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        through: u64,
    ) -> StoreResult<()>;
    /// The documents of the project with such edits.
    async fn documents_written_live(&mut self, project: ProjectId) -> StoreResult<Vec<DocumentId>>;
    /// The documents whose edits are to become a version, without those of projects that take no changes.
    async fn live_documents_due(
        &mut self,
        due: LiveDue,
    ) -> StoreResult<Vec<(ProjectId, DocumentId)>>;
}

/// A joint text with the edits that were put into it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JointText {
    /// What it says.
    pub text: String,
    /// The text with all that is known of it, to go on from.
    pub state: Vec<u8>,
}

/// A joint text once it says something else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JointTurn {
    /// The state.
    pub state: Vec<u8>,
    /// Whether anything was written for that, and not only removed.
    pub has_written: bool,
}

/// What a joint text has of what somebody says they know of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JointLook {
    /// What it says.
    pub text: String,
    /// Whether anything that the writer wrote is in it.
    pub has_writer: bool,
    /// Whether it has all that they know; not when what they say cannot be read.
    pub has_all: bool,
}

/// Puts together what several people wrote into one text at the same time.
pub trait JointTexts: Send + Sync {
    /// A number from chance, for a lineage or for what yw writes itself.
    fn number(&self) -> u64;
    /// The state of a text that nobody has written into yet, begun under the number `writer`.
    ///
    /// # Errors
    /// [`StoreError::Corrupt`](super::StoreError::Corrupt) when it cannot be made.
    fn begin(&self, text: &str, writer: u64) -> StoreResult<Vec<u8>>;
    /// The state once its text is `text`, where no more than differs was replaced under the number `writer`;
    /// `None` when that is its text.
    ///
    /// # Errors
    /// [`StoreError::Corrupt`](super::StoreError::Corrupt) when it is no state.
    fn turn_into(&self, state: &[u8], text: &str, writer: u64) -> StoreResult<Option<JointTurn>>;
    /// The state with these edits in it.
    ///
    /// # Errors
    /// [`StoreError::Corrupt`](super::StoreError::Corrupt) when it is no state, or an edit is none of it.
    fn gather(&self, state: &[u8], edits: &[&[u8]]) -> StoreResult<JointText>;
    /// Compares the state with these edits in it to what somebody has: to `known`, in which their program said how
    /// far it knows the text, and to the number of a writer.
    ///
    /// # Errors
    /// As [`Self::gather`].
    fn look(
        &self,
        state: &[u8],
        edits: &[&[u8]],
        known: &[u8],
        writer: u64,
    ) -> StoreResult<JointLook>;
}
