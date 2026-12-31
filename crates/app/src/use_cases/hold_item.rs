//! A member holding an item until something happens.

use std::sync::Arc;

use yw_domain::ids::{HoldId, ItemId};
use yw_domain::item::{
    Hold, HoldKind, HoldText, ItemError, NeedsPerson, Reaches, SendingKey, UntilCommit, WaitFor,
    wait_for,
};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, IdGen, Store, StoreError};
use crate::records::SourceKey;
use crate::use_cases::DependencyChange;
use crate::use_cases::add_dependency::record_dependency;
use crate::use_cases::lookups::existing_item;
use crate::work::Work;

#[path = "run_question_hold.rs"]
mod run_question_hold;
pub use run_question_hold::RunQuestionHold;

/// What a member asks an item to wait for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoldAsk {
    /// Another item reaching a point: done, merged or deployed to an environment.
    UntilItem {
        /// The item waited for.
        item: ItemId,
        /// How far its work gets.
        reaches: Reaches,
    },
    /// A commit of a repository deployed to an environment.
    UntilCommit(UntilCommit),
    /// A person's decision, or an outside party's answer.
    NeedsPerson,
}

/// The hold a member asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldItemInput {
    /// The item held.
    pub item: ItemId,
    /// What it waits for.
    pub wait: HoldAsk,
    /// What the hold says to the person reading why the item waits.
    pub text: HoldText,
    /// The key of a scripted hold, so that sending it again answers the hold it made; admins
    /// only.
    pub source_key: Option<SourceKey>,
}

/// What a request to hold an item made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoldMade {
    /// The item holds a hold.
    Held {
        /// The hold.
        hold: Hold,
        /// Whether the hold was stored before, under the key the request gave.
        existing: bool,
    },
    /// Waiting until another item is done is what a dependency means: the item became blocked
    /// by the other instead of held.
    Dependency(Box<DependencyChange>),
}

/// Holds an item until another item's pull request is merged or its work deployed, a commit is
/// deployed, or a person lifts the hold. Asked to wait until another item is done, it records a
/// dependency instead; asked to wait for an item that already got as far as the hold asks, it
/// refuses, since no fact still to come would lift that hold. A hold sent with a key the project
/// already stores answers that hold and changes nothing.
pub struct HoldItem {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
}

impl HoldItem {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Holds the item, or records the dependency.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration, or for a key given by a member who is not an
    /// admin or kept for what members send; [`AppError::NotFound`] for an unknown item; [`AppError::Dependency`] for a
    /// dependency that would close a cycle; [`AppError::Item`] for a hold on an item that already
    /// got as far as it asks; [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor, input: HoldItemInput) -> Result<HoldMade, AppError> {
        actor.require_person()?;
        if let Some(key) = &input.source_key {
            actor.require_admin()?;
            if key.is_of_sending() {
                return Err(AppError::Forbidden);
            }
        }
        self.record(actor, input, None).await
    }

    /// Holds the item under a key of the sending, which a member gives to each hold they ask for: the
    /// same key sent again for the item, after an answer that was lost, answers the hold it made. A
    /// dependency takes no key, since asking for one again changes nothing.
    ///
    /// # Errors
    /// As [`HoldItem::execute`]; [`AppError::Forbidden`] for a hold that has a script's key too.
    pub async fn execute_sent(
        &self,
        actor: &Actor,
        mut input: HoldItemInput,
        key: &SendingKey,
    ) -> Result<HoldMade, AppError> {
        actor.require_person()?;
        if input.source_key.is_some() {
            return Err(AppError::Forbidden);
        }
        input.source_key = Some(SourceKey::of_sending(actor.member, input.item, key));
        self.record(actor, input, None).await
    }

    /// Creates or recovers the member's run question hold.
    ///
    /// # Errors
    /// A role, item or store error.
    pub async fn run_question(
        &self,
        actor: &Actor,
        item: ItemId,
        question: &RunQuestionHold,
    ) -> Result<HoldMade, AppError> {
        actor.require_person()?;
        self.record(actor, question.input(actor, item)?, Some(question))
            .await
    }

    /// Resolves an active run question hold independently of the item view.
    ///
    /// # Errors
    /// A role, item or store error.
    pub async fn find_run_question(
        &self,
        actor: &Actor,
        item: ItemId,
        question: &RunQuestionHold,
    ) -> Result<Option<HoldId>, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        existing_item(&mut work, item).await?;
        let key = question.key(actor, item);
        Ok(question
            .find(&mut work, actor, item, &key)
            .await?
            .map(|(hold, _)| hold.id))
    }

    async fn record(
        &self,
        actor: &Actor,
        input: HoldItemInput,
        question: Option<&RunQuestionHold>,
    ) -> Result<HoldMade, AppError> {
        let now = self.clock.now();
        let project = actor.project;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        if let Some(key) = &input.source_key {
            let found = if let Some(question) = question {
                question.find(&mut work, actor, input.item, key).await?
            } else {
                work.hold_by_source_key(project, key)
                    .await?
                    .map(|(_, hold)| (hold, false))
            };
            if let Some((hold, legacy)) = found {
                if legacy {
                    work.set_hold_source_key(project, hold.id, key).await?;
                    work.commit_quietly().await?;
                }
                return Ok(HoldMade::Held {
                    hold,
                    existing: true,
                });
            }
        }
        let kind = match input.wait {
            HoldAsk::UntilItem {
                item: other,
                reaches,
            } => {
                let awaited = existing_item(&mut work, other).await?;
                match wait_for(awaited.id, reaches) {
                    WaitFor::Dependency { .. } => {
                        let held = existing_item(&mut work, input.item).await?;
                        let change =
                            record_dependency(&mut work, actor.member, held, awaited, now).await?;
                        work.commit(&*self.notifier).await?;
                        return Ok(HoldMade::Dependency(Box::new(change)));
                    }
                    WaitFor::Hold(HoldKind::UntilItem(until)) => {
                        let merged = work.computed_links(project, awaited.id).await?.merged();
                        if until.already_met(awaited.status, &merged) {
                            return Err(ItemError::HoldAlreadyMet {
                                item: until.item,
                                reaches: until.reaches,
                            }
                            .into());
                        }
                        HoldKind::UntilItem(until)
                    }
                    WaitFor::Hold(kind) => kind,
                }
            }
            HoldAsk::UntilCommit(until) => HoldKind::UntilCommit(until),
            HoldAsk::NeedsPerson => HoldKind::NeedsPerson(NeedsPerson {}),
        };
        let mut item = work.aggregate(input.item).await?;
        let id = HoldId(self.ids.next());
        let events = item.hold(id, kind, input.text, actor.member, now);
        work.save_item(&item, now, events).await?;
        if let Some(key) = &input.source_key {
            work.set_hold_source_key(project, id, key).await?;
        }
        let hold = item
            .state()
            .holds
            .iter()
            .find(|hold| hold.id == id)
            .cloned()
            .ok_or_else(|| {
                AppError::Store(StoreError::Corrupt {
                    what: format!("hold {id} is not on item {} after it was set", input.item),
                })
            })?;
        work.commit(&*self.notifier).await?;
        Ok(HoldMade::Held {
            hold,
            existing: false,
        })
    }
}

/// A member lifting a hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiftHoldInput {
    /// The item.
    pub item: ItemId,
    /// The hold.
    pub hold: HoldId,
    /// Why.
    pub reason: yw_domain::item::ChangeReason,
}

/// The hold lifted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiftedHold {
    /// The item.
    pub item: ItemId,
    /// The hold.
    pub hold: HoldId,
}

/// Lifts a hold of any kind, a hold that needs a person included: only a member lifts that one.
pub struct LiftHold {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl LiftHold {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Lifts the hold.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item;
    /// [`AppError::Item`] for a hold the item does not hold; [`AppError::Store`] when the store
    /// fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: LiftHoldInput,
    ) -> Result<LiftedHold, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut item = work.aggregate(input.item).await?;
        let events = item.lift(input.hold, actor.member, input.reason, now)?;
        work.save_item(&item, now, events).await?;
        work.commit(&*self.notifier).await?;
        Ok(LiftedHold {
            item: input.item,
            hold: input.hold,
        })
    }
}
