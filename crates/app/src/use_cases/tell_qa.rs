//! A member telling what a check of an item's work came to.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_domain::ids::{HoldId, ItemId};
use yw_domain::item::QaReport;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, IdGen, Store, StoreError};
use crate::use_cases::qa_outcomes::{NamedQaOutcome, outcomes_on};
use crate::work::Work;

/// What a member says a check came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TellQaInput {
    /// The item whose work was checked.
    pub item: ItemId,
    /// What the check came to.
    pub report: QaReport,
}

/// The outcome an item keeps once it was told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QaRecorded {
    /// The item.
    pub item: ItemId,
    /// Its outcome.
    pub outcome: NamedQaOutcome,
    /// Whether the item had this outcome already, so nothing was recorded.
    pub existing: bool,
}

/// Records what a check of an item's work came to, beside its stage: the stage moves by the acts that
/// move it, and never by an outcome. When a person has to decide something, the item is held for them
/// with it, in the same transaction.
pub struct TellQa {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
}

impl TellQa {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Records the outcome.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item;
    /// [`AppError::Item`] for one that is open or dropped; [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor, input: TellQaInput) -> Result<QaRecorded, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut item = work.aggregate(input.item).await?;
        let hold = HoldId(self.ids.next());
        let events = item.tell_qa(input.report, hold, actor.member, now)?;
        let existing = events.is_empty();
        work.save_item(&item, now, events).await?;
        let outcome = outcomes_on(&mut work, &BTreeSet::from([input.item]))
            .await?
            .remove(&input.item)
            .ok_or_else(|| {
                AppError::Store(StoreError::Corrupt {
                    what: format!("item {} has no outcome after it was told", input.item),
                })
            })?;
        work.commit(&*self.notifier).await?;
        Ok(QaRecorded {
            item: input.item,
            outcome,
            existing,
        })
    }
}
