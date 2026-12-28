//! The rows the store keeps of a project's labels.

use async_trait::async_trait;

use yw_domain::ids::ProjectId;
use yw_domain::label::{Label, LabelName};

use super::store::StoreResult;
use crate::records::KeptLabel;

/// The labels of each project, one of a name. An item keeps its labels by their names
/// ([`ItemState::labels`](yw_domain::item::ItemState::labels)) and has none but those of its project,
/// so what happens to a label here happens to it on every item.
#[async_trait]
pub trait LabelRows: Send {
    /// The labels of the project, by name.
    async fn labels(&mut self, project: ProjectId) -> StoreResult<Vec<KeptLabel>>;
    /// Keeps a label, in place of the one of that name. The items that have it go on having it.
    async fn put_label(&mut self, project: ProjectId, label: &Label) -> StoreResult<()>;
    /// Gives the label `before` the name `after`, which no other label has, also on the items that
    /// have it.
    async fn rename_label(
        &mut self,
        project: ProjectId,
        before: &LabelName,
        after: &LabelName,
    ) -> StoreResult<()>;
    /// Deletes the label of that name, if there is one, and takes it off the items that have it.
    async fn delete_label(&mut self, project: ProjectId, name: &LabelName) -> StoreResult<()>;
}
