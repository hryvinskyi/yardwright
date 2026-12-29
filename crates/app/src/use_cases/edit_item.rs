//! A member changing an item's fields.

use std::sync::Arc;

use yw_domain::event::EventKind;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::ItemId;
use yw_domain::item::{
    ChangeReason, FieldChange, FieldEdit, ItemChanges, ItemField, ItemState, Listed, NameList,
    Priority, Severity, Summary, Title, may_be_part,
};
use yw_domain::settings::ItemLists;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::outbox;
use crate::ports::{Clock, EventNotifier, Store};
use crate::publishing::{Plan, Publisher};
use crate::use_cases::labels::{Labelling, labelled};
use crate::work::Work;

/// The fields a member asks to change, by the names a person gives the listed ones; a field left
/// `None` is not touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditItemInput {
    /// The item.
    pub item: ItemId,
    /// The title.
    pub title: Option<Title>,
    /// The priority.
    pub priority: Option<Priority>,
    /// The severity.
    pub severity: Option<FieldEdit<Severity>>,
    /// The module, one of those the project's settings list.
    pub module: Option<FieldEdit<String>>,
    /// The environment, one of those the project's settings list.
    pub environment: Option<FieldEdit<String>>,
    /// The work type, one of those the project's settings list.
    pub work_type: Option<FieldEdit<String>>,
    /// The summary; an empty one takes the summary away.
    pub summary: Option<Summary>,
    /// The summary the edit was made from, empty for none: an item that has another by now keeps
    /// every field as it is, unless that is already the one the change asks for.
    pub only_from_summary: Option<Summary>,
    /// The item it is part of.
    pub parent: Option<FieldEdit<ItemId>>,
    /// The item it must be part of for `parent` to change: one that is part of another by now, or of
    /// none, stays there, and the rest of the edit is made.
    pub only_from_parent: Option<ItemId>,
    /// The labels to put on it and to take off it.
    pub labelling: Labelling,
    /// Why.
    pub reason: ChangeReason,
}

impl EditItemInput {
    /// A change of no field yet, of `item`, for `reason`.
    pub fn new(item: ItemId, reason: ChangeReason) -> Self {
        Self {
            item,
            title: None,
            priority: None,
            severity: None,
            module: None,
            environment: None,
            work_type: None,
            summary: None,
            only_from_summary: None,
            parent: None,
            only_from_parent: None,
            labelling: Labelling::default(),
            reason,
        }
    }

    /// The change, each listed name checked against the project's lists. Its labels are left out: what
    /// they become depends on those the item has.
    fn changes(self, lists: &ItemLists) -> Result<ItemChanges, AppError> {
        Ok(ItemChanges {
            title: self.title,
            priority: self.priority,
            severity: self.severity,
            module: listed(self.module, lists)?,
            environment: listed(self.environment, lists)?,
            work_type: listed(self.work_type, lists)?,
            summary: self.summary,
            only_from_summary: self.only_from_summary,
            areas_hint: None,
            parent: self.parent,
            labels: None,
        })
    }
}

/// A name given for a listed field, as a name of its list.
fn listed<L: NameList>(
    edit: Option<FieldEdit<String>>,
    lists: &ItemLists,
) -> Result<Option<FieldEdit<Listed<L>>>, AppError> {
    Ok(match edit {
        None => None,
        Some(FieldEdit::Clear) => Some(FieldEdit::Clear),
        Some(FieldEdit::Set(name)) => Some(FieldEdit::Set(Listed::parse(&name, lists)?)),
    })
}

/// The item after the edit, and each field that changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditedItem {
    /// The item as it is now.
    pub state: ItemState,
    /// Each field that changed, with its value before and after; empty when nothing changed.
    pub changes: Vec<FieldChange>,
}

/// Changes an item's fields. A listed field takes only a name the project's settings list for
/// it, and a change naming any other is refused whole before anything is written; so is one that puts
/// a label on it that the project does not have. Every field
/// that changes is recorded in one change carrying the member, the reason and each value before
/// and after; an edit that changes nothing records nothing.
///
/// In a project that writes to a tracker, an edit that changes an unpublished item's severity
/// asks the project's rule for publishing again, as the item's creation did: when the rule
/// publishes it now, its opening is filed for the worker in the edit's transaction, and the
/// tracker is not asked while the member waits.
pub struct EditItem {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
    publisher: Publisher,
}

impl EditItem {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
            publisher: Publisher::new(deps),
        }
    }

    /// Makes the edit.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Item`] for a name the project's list
    /// does not hold, and for an item whose summary is neither the one the edit was made from
    /// nor already the one it asks for;
    /// [`AppError::NotFound`] for an unknown item, the one it is to be part of
    /// included; [`AppError::Parent`] when it may not be part of that one; [`AppError::Label`] for a
    /// label to put on it that the project does not have, and for labels that do not go together;
    /// [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: EditItemInput,
    ) -> Result<EditedItem, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let settings = work.project_settings(&self.hot_rules).await?;
        let id = input.item;
        let reason = input.reason.clone();
        let only_from_parent = input.only_from_parent;
        let labelling = input.labelling.clone();
        let mut changes = input.changes(settings.lists())?;
        let mut item = work.aggregate(id).await?;
        if only_from_parent.is_some() && item.state().parent != only_from_parent {
            changes.parent = None;
        }
        if let Some(FieldEdit::Set(parent)) = changes.parent {
            work.aggregate(parent).await?;
            may_be_part(&work.subtasks(actor.project).await?, id, parent)?;
        }
        changes.labels = Some(labelled(&mut work, Some(&item.state().labels), &labelling).await?);
        let events = item.edit(changes, actor.member, reason)?;
        let changes = events
            .iter()
            .find_map(|event| {
                if let EventKind::ItemChanged(changed) = event {
                    Some(changed.changes.clone())
                } else {
                    None
                }
            })
            .unwrap_or_default();
        work.save_item(&item, now, events).await?;
        if changes
            .iter()
            .any(|change| change.field == ItemField::Severity)
        {
            let plan = self
                .publisher
                .plan(&mut work, actor, &settings, item.state(), false, false)
                .await?;
            if let Plan::Due(due) = plan {
                outbox::open_later(
                    &mut *work,
                    actor.project,
                    id,
                    due.into_issue(),
                    Some(actor.member),
                    now,
                )
                .await?;
            }
        }
        work.commit(&*self.notifier).await?;
        Ok(EditedItem {
            state: item.into_state(),
            changes,
        })
    }
}
