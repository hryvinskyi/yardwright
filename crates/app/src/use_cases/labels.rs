//! The labels a project's members mark its items with.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_domain::colour::Colour;
use yw_domain::event::{EventKind, LabelChanged};
use yw_domain::label::{Label, LabelChange, LabelName, decide_saving, labelled as decide_labelled};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, LabelRefused};
use crate::ports::{Clock, EventNotifier, Store};
use crate::records::KeptLabel;
use crate::work::Work;

/// Reads and changes the labels of the caller's project. Every member makes, renames, recolours and
/// deletes them; an integration only reads them. What becomes of a label becomes of it on every item
/// that has it, and is told as one event of the project, not as a change of each item.
pub struct Labels {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl Labels {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// The labels of the project, by name.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub async fn list(&self, actor: &Actor) -> Result<Vec<KeptLabel>, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        Ok(work.labels(actor.project).await?)
    }

    /// Keeps the label `name`, in place of the one `instead_of` names, as [`decide_saving`] has it.
    /// The same saving repeated after a lost answer changes nothing and tells nothing.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Label`] when another label has the
    /// name or the project has as many as it may; [`AppError::NotFound`] when the label to replace
    /// is not there; [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`] when the project takes
    /// no changes; [`AppError::Store`] when the store fails.
    pub async fn save(
        &self,
        actor: &Actor,
        name: &LabelName,
        colour: Option<Colour>,
        instead_of: Option<&LabelName>,
    ) -> Result<(), AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let kept: Vec<Label> = work
            .labels(actor.project)
            .await?
            .into_iter()
            .map(|kept| kept.label)
            .collect();
        let changes = decide_saving(&kept, name, colour, instead_of)
            .map_err(|refused| LabelRefused::of(refused, name, instead_of))?;
        self.make(work, actor, name, changes).await
    }

    /// Deletes the label of that name, takes it off every item, and answers how many had it. Deleted
    /// again, it changes nothing.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::ProjectMoved`] or
    /// [`AppError::ProjectEnds`] when the project takes no changes; [`AppError::Store`] when the
    /// store fails.
    pub async fn delete(&self, actor: &Actor, name: &LabelName) -> Result<u64, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let kept = work.labels(actor.project).await?;
        let Some(kept) = kept.into_iter().find(|kept| kept.label.name == *name) else {
            return Ok(0);
        };
        let items = kept.items;
        self.make(work, actor, name, vec![LabelChange::Deleted { items }])
            .await?;
        Ok(items)
    }

    /// Makes each of `changes` of the label `name`, tells it, and commits; with none, leaves the
    /// store as it is.
    async fn make(
        &self,
        mut work: Work,
        actor: &Actor,
        name: &LabelName,
        changes: Vec<LabelChange>,
    ) -> Result<(), AppError> {
        if changes.is_empty() {
            return Ok(());
        }
        let now = self.clock.now();
        let project = actor.project;
        for change in changes {
            match &change {
                LabelChange::Created { colour } | LabelChange::Recoloured { after: colour, .. } => {
                    let label = Label {
                        name: name.clone(),
                        colour: *colour,
                    };
                    work.put_label(project, &label).await?;
                }
                LabelChange::Renamed { before } => {
                    work.rename_label(project, before, name).await?;
                }
                LabelChange::Deleted { .. } => work.delete_label(project, name).await?,
            }
            let told = LabelChanged {
                by: actor.member,
                label: name.clone(),
                change,
            };
            work.record(now, EventKind::LabelChanged(told)).await?;
        }
        work.commit(&*self.notifier).await
    }
}

/// The labels asked for an item: those to put on it, and those to take off it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Labelling {
    /// To put on: labels of the project.
    pub add: BTreeSet<LabelName>,
    /// To take off; one the item or the project does not have changes nothing.
    pub remove: BTreeSet<LabelName>,
}

/// The labels of an item once `asked` is done to it: `now` are those it has, `None` for one that is
/// about to be created.
///
/// # Errors
/// [`AppError::Label`] for a label to put on that the project does not have, for one asked for both
/// ways, and for more than an item may have; [`AppError::Store`] when the store fails.
pub(super) async fn labelled(
    work: &mut Work,
    now: Option<&BTreeSet<LabelName>>,
    asked: &Labelling,
) -> Result<BTreeSet<LabelName>, AppError> {
    if !asked.add.is_empty() {
        let project = work.project_id();
        let kept = work.labels(project).await?;
        let labels: Vec<LabelName> = kept.into_iter().map(|kept| kept.label.name).collect();
        if let Some(name) = asked.add.iter().find(|name| !labels.contains(name)) {
            let name = name.clone();
            return Err(LabelRefused::Unknown { name, labels }.into());
        }
    }
    let none = BTreeSet::new();
    decide_labelled(now.unwrap_or(&none), &asked.add, &asked.remove).map_err(|refused| {
        LabelRefused::OnItem {
            refused,
            is_new: now.is_none(),
        }
        .into()
    })
}

#[cfg(test)]
mod tests;
