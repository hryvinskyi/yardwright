//! The labels of the in-memory store.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;

use yw_domain::colour::Colour;
use yw_domain::ids::ProjectId;
use yw_domain::label::{Label, LabelName};

use super::MemoryTx;
use crate::ports::{LabelRows, StoreResult};
use crate::records::KeptLabel;

/// The colour of each label, by its project and its name.
pub(super) type LabelState = BTreeMap<(ProjectId, LabelName), Colour>;

impl MemoryTx {
    /// The labels of each item of the project.
    fn labels_on_items(
        &mut self,
        project: ProjectId,
    ) -> impl Iterator<Item = &mut BTreeSet<LabelName>> {
        let parts = self.work.item_parts.iter_mut();
        parts
            .filter(move |((of, _), _)| *of == project)
            .map(|(_, parts)| &mut parts.labels)
    }
}

#[async_trait]
impl LabelRows for MemoryTx {
    async fn labels(&mut self, project: ProjectId) -> StoreResult<Vec<KeptLabel>> {
        let kept: Vec<Label> = (self.work.labels.iter())
            .filter(|((of, _), _)| *of == project)
            .map(|((_, name), colour)| Label {
                name: name.clone(),
                colour: *colour,
            })
            .collect();
        Ok(kept
            .into_iter()
            .map(|label| {
                let on_items = self.labels_on_items(project);
                let having = on_items.filter(|on| on.contains(&label.name));
                let items = having.fold(0, |so_far, _| so_far + 1);
                KeptLabel { label, items }
            })
            .collect())
    }

    async fn put_label(&mut self, project: ProjectId, label: &Label) -> StoreResult<()> {
        let key = (project, label.name.clone());
        self.work.labels.insert(key, label.colour);
        Ok(())
    }

    async fn rename_label(
        &mut self,
        project: ProjectId,
        before: &LabelName,
        after: &LabelName,
    ) -> StoreResult<()> {
        let Some(colour) = self.work.labels.remove(&(project, before.clone())) else {
            return Ok(());
        };
        self.work.labels.insert((project, after.clone()), colour);
        for labels in self.labels_on_items(project) {
            if labels.remove(before) {
                labels.insert(after.clone());
            }
        }
        Ok(())
    }

    async fn delete_label(&mut self, project: ProjectId, name: &LabelName) -> StoreResult<()> {
        self.work.labels.remove(&(project, name.clone()));
        for labels in self.labels_on_items(project) {
            labels.remove(name);
        }
        Ok(())
    }
}
