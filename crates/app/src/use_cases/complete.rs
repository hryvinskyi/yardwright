//! Completing a claim.

use std::sync::Arc;

use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ref_scheme::RefSchemeRegistry;

use yw_domain::claim::decide_complete;
use yw_domain::event::{self, EventKind};
use yw_domain::ids::ItemId;
use yw_domain::item::{Evidence, ItemStatus};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::named::{EndedClaim, ItemName, Names, refuse};
use crate::ports::{Clock, EventNotifier, IdGen, Store};
use crate::use_cases::claim_ending::{Ending, end_claim};
use crate::use_cases::give_evidence::take_evidence;
use crate::use_cases::handover::Handovers;
use crate::use_cases::lookups::existing_item;
use crate::work::Work;

/// The claim to complete, with the evidence of its work when there is some.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompleteInput {
    /// The item.
    pub item: ItemId,
    /// What was verified, where, with what result.
    pub evidence: Option<Evidence>,
}

impl From<ItemId> for CompleteInput {
    fn from(item: ItemId) -> Self {
        Self {
            item,
            evidence: None,
        }
    }
}

/// Completes the caller's claim on an item; the item is done. Evidence given with it is taken
/// first, in the same transaction, so it is recorded before the completion. In the same
/// transaction every area another claim waited for it to hand over moves to that claim.
pub struct Complete {
    ref_schemes: Arc<RefSchemeRegistry>,
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
}

impl Complete {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            ref_schemes: deps.ref_schemes.clone(),
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
        }
    }

    /// Completes the claim, answering the claim that ended with its holder's handle.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item;
    /// [`AppError::HolderOnly`] when nobody or another member holds it; [`AppError::Store`] when
    /// the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: impl Into<CompleteInput>,
    ) -> Result<EndedClaim, AppError> {
        actor.require_person()?;
        let input = input.into();
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let item = existing_item(&mut work, input.item).await?;
        let current = work.claim(actor.project, item.id).await?;
        let completed = match decide_complete(current.as_ref(), actor.member) {
            Ok(completed) => completed,
            Err(reason) => return Err(refuse(&mut work, reason).await),
        };
        if let Some(evidence) = &input.evidence {
            take_evidence(&mut work, item.id, evidence, actor.member, now).await?;
        }
        let ending = Ending {
            status: ItemStatus::Done,
            event: EventKind::Completed(event::Completed {
                item: item.id,
                member: completed.claim.member,
            }),
        };
        let settings = work.project_settings(&self.hot_rules).await?;
        let handovers = Handovers {
            ids: &*self.ids,
            schemes: &self.ref_schemes,
            settings: &settings,
            now,
        };
        end_claim(&mut work, &completed.claim, ending, &handovers).await?;
        let ended = EndedClaim {
            claim: Names::load(&mut work).await?.claim(completed.claim)?,
            item: ItemName::of(&item, &self.ref_schemes),
        };
        work.commit(&*self.notifier).await?;
        Ok(ended)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::use_cases::testing::Env;
    use crate::use_cases::{ClaimItem, ClaimItemInput};

    async fn bob_claims(env: &Env, item: ItemId) {
        ClaimItem::new(&env.deps)
            .execute(
                &env.bob.actor,
                ClaimItemInput {
                    branches: Default::default(),
                    wide: None,
                    item,
                    session: env.bob.session,
                    areas: Vec::new(),
                    kind: None,
                },
            )
            .await
            .unwrap();
    }

    async fn status(env: &Env, item: ItemId) -> ItemStatus {
        let mut tx = env.deps.store.begin().await.unwrap();
        tx.item(env.project, item).await.unwrap().unwrap().status
    }

    #[tokio::test]
    async fn the_holder_completes_and_the_item_is_done() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#1").await;
        bob_claims(&env, item).await;
        let before = env.events().await.len();
        Complete::new(&env.deps)
            .execute(&env.bob.actor, item)
            .await
            .unwrap();
        assert_eq!(
            env.kinds_after(before).await,
            [EventKind::Completed(event::Completed {
                item,
                member: env.bob.actor.member
            })]
        );
        assert_eq!(status(&env, item).await, ItemStatus::Done);
    }
}
