//! Releasing a claim.

use std::sync::Arc;

use time::{Duration, OffsetDateTime};

use yw_domain::claim::{Claim, HolderOnly, decide_release};
use yw_domain::event::{self, EventKind};
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::item::ItemStatus;
use yw_domain::ref_scheme::RefSchemeRegistry;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::named::{EndedClaim, ItemName, Names, refuse};
use crate::ports::{Clock, EventNotifier, IdGen, Store};
use crate::use_cases::claim_ending::{Ending, end_claim};
use crate::use_cases::handover::Handovers;
use crate::use_cases::lookups::existing_item;
use crate::work::Work;

/// Whether an event at `at` is the one that opened the claim made at `claimed_at`. A store can hold
/// claims whose instant was read from the clock right after their event's, so the two may differ by
/// less than anybody could take to claim an item twice.
pub(crate) fn opened_claim(at: OffsetDateTime, claimed_at: OffsetDateTime) -> bool {
    (at - claimed_at).abs() < Duration::milliseconds(1)
}

/// Releases the caller's claim on an item, live or stale; the item is open again. In the same
/// transaction every area another claim waited for it to hand over moves to that claim.
pub struct Release {
    ref_schemes: Arc<RefSchemeRegistry>,
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
}

impl Release {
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

    /// Releases the claim, answering the claim that ended with its holder's handle.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item; [`AppError::HolderOnly`] when nobody or another
    /// member holds it; [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor, item: ItemId) -> Result<EndedClaim, AppError> {
        self.release(actor, item, None).await
    }

    /// Releases the member's working claim only if it still belongs to the expected session and
    /// was taken at the expected time.
    ///
    /// # Errors
    /// The release errors, including `no_claim` if the expected working claim is no longer held.
    pub async fn execute_owned(
        &self,
        actor: &Actor,
        item: ItemId,
        session: SessionId,
        claimed_at: OffsetDateTime,
    ) -> Result<EndedClaim, AppError> {
        self.release(actor, item, Some((session, Some(claimed_at))))
            .await
    }

    /// Releases the working claim the session itself first took, after a lost acquisition answer.
    ///
    /// # Errors
    /// The release errors, including `no_claim` if claim history cannot establish ownership.
    pub async fn execute_acquired(
        &self,
        actor: &Actor,
        item: ItemId,
        session: SessionId,
    ) -> Result<EndedClaim, AppError> {
        self.release(actor, item, Some((session, None))).await
    }

    async fn release(
        &self,
        actor: &Actor,
        item: ItemId,
        expected: Option<(SessionId, Option<OffsetDateTime>)>,
    ) -> Result<EndedClaim, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let item = existing_item(&mut work, item).await?;
        let current = work.claim(actor.project, item.id).await?;
        if let Some((session, claimed_at)) = expected {
            let Some(claim) = current.as_ref().filter(|claim| {
                claim.member == actor.member && claim.session == session && claim.is_working()
            }) else {
                return Err(refuse(&mut work, HolderOnly::NoClaim).await);
            };
            let confirmed = match claimed_at {
                Some(at) => claim.claimed_at == at,
                None => session_acquired_claim(&mut work, claim).await?,
            };
            if !confirmed {
                return Err(refuse(&mut work, HolderOnly::NoClaim).await);
            }
        }
        let released = match decide_release(current.as_ref(), actor.member) {
            Ok(released) => released,
            Err(reason) => return Err(refuse(&mut work, reason).await),
        };
        let ending = Ending {
            status: ItemStatus::Open,
            event: EventKind::Released(event::Released {
                item: item.id,
                member: released.claim.member,
            }),
        };
        let settings = work.project_settings(&self.hot_rules).await?;
        let handovers = Handovers {
            ids: &*self.ids,
            schemes: &self.ref_schemes,
            settings: &settings,
            now,
        };
        end_claim(&mut work, &released.claim, ending, &handovers).await?;
        let ended = EndedClaim {
            claim: Names::load(&mut work).await?.claim(released.claim)?,
            item: ItemName::of(&item, &self.ref_schemes),
        };
        work.commit(&*self.notifier).await?;
        Ok(ended)
    }
}

/// Resolves the latest opening by event order, including claims opened at the same clock time.
async fn session_acquired_claim(work: &mut Work, claim: &Claim) -> Result<bool, AppError> {
    const PAGE: usize = 100;
    let project = work.project_id();
    let mut before = None;
    loop {
        let events = work.item_events(project, claim.item, before, PAGE).await?;
        for event in &events {
            if let EventKind::Claimed(origin) = &event.kind {
                return Ok(origin.member == claim.member
                    && origin.session == claim.session
                    && opened_claim(event.at, claim.claimed_at));
            }
            if matches!(event.kind, EventKind::TakenOver(_)) {
                return Ok(false);
            }
        }
        if events.len() < PAGE {
            return Ok(false);
        }
        before = events.last().map(|event| event.id);
    }
}

#[cfg(test)]
mod tests {
    #[path = "acquired_tests.rs"]
    mod acquired_tests;
    #[path = "owned_tests.rs"]
    mod owned_tests;

    use time::Duration;

    use yw_domain::area::QualifiedArea;
    use yw_domain::event::{GrantEnd, GrantRevoked};
    use yw_domain::handle::Handle;
    use yw_domain::paths::RepoPath;

    use super::*;
    use crate::error::AppError;
    use crate::named::Refusal;
    use crate::use_cases::testing::Env;
    use crate::use_cases::{
        ClaimItem, ClaimItemInput, Complete, EditCheck, EditCheckInput, Grant, GrantInput,
    };

    async fn claim(
        env: &Env,
        who: &crate::use_cases::testing::Person,
        item: ItemId,
        areas: &[&str],
    ) {
        ClaimItem::new(&env.deps)
            .execute(
                &who.actor,
                ClaimItemInput {
                    branches: Default::default(),
                    wide: None,
                    item,
                    session: who.session,
                    areas: areas.iter().map(|a| (*a).to_owned()).collect(),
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
    async fn the_holder_releases_and_the_item_is_open_again() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#1").await;
        claim(&env, &env.bob, item, &["billing"]).await;
        EditCheck::new(&env.deps)
            .execute(
                &env.bob.actor,
                EditCheckInput {
                    session: env.bob.session,
                    paths: vec![RepoPath::parse("default:config/app.yaml").unwrap()],
                    reserve: true,
                    checkout: None,
                    worktree: None,
                },
            )
            .await
            .unwrap();
        env.advance(Duration::hours(30));
        let before = env.events().await.len();
        let released = Release::new(&env.deps)
            .execute(&env.bob.actor, item)
            .await
            .unwrap();
        assert_eq!(released.claim.claim.member, env.bob.actor.member);
        assert_eq!(released.claim.holder.as_str(), "bob");
        assert_eq!(released.item.id, item);
        assert_eq!(
            released.item.external_ref.as_ref().map(ToString::to_string),
            Some("gh:acme/widgets#1".to_owned()),
            "the item is named by its reference"
        );
        assert_eq!(
            env.kinds_after(before).await,
            [EventKind::Released(event::Released {
                item,
                member: env.bob.actor.member
            })]
        );
        assert_eq!(status(&env, item).await, ItemStatus::Open);
        let mut tx = env.deps.store.begin().await.unwrap();
        assert_eq!(tx.claim(env.project, item).await.unwrap(), None);
        assert!(tx.shared_paths(env.project).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn only_the_holder_releases_or_completes() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#1").await;
        let release = Release::new(&env.deps);
        let complete = Complete::new(&env.deps);
        assert_eq!(
            release
                .execute(&env.bob.actor, item)
                .await
                .unwrap_err()
                .code(),
            "no_claim"
        );
        claim(&env, &env.bob, item, &[]).await;
        let before = env.events().await.len();
        assert_eq!(
            release
                .execute(&env.alice.actor, item)
                .await
                .unwrap_err()
                .code(),
            "not_holder"
        );
        let refused = complete.execute(&env.alice.actor, item).await.unwrap_err();
        assert_eq!(refused.code(), "not_holder");
        assert!(matches!(
            &refused,
            AppError::HolderOnly(Refusal { member: Some(handle), .. }) if handle.as_str() == "bob"
        ));
        assert_eq!(
            release
                .execute(&env.alice.actor, ItemId(9999))
                .await
                .unwrap_err()
                .code(),
            "not_found"
        );
        assert_eq!(env.events().await.len(), before);
    }

    #[tokio::test]
    async fn a_released_claim_ends_the_grants_given_to_it() {
        let env = Env::new().await;
        let alices = env.item("gh:acme/widgets#1").await;
        let bobs = env.item("gh:acme/widgets#2").await;
        claim(&env, &env.alice, alices, &["billing"]).await;
        claim(&env, &env.bob, bobs, &[]).await;
        let granted = Grant::new(&env.deps)
            .execute(
                &env.alice.actor,
                GrantInput {
                    item: bobs,
                    area: "billing".to_owned(),
                    to: Handle::parse("bob").unwrap(),
                },
            )
            .await
            .unwrap();
        let before = env.events().await.len();
        Release::new(&env.deps)
            .execute(&env.bob.actor, bobs)
            .await
            .unwrap();
        let kinds = env.kinds_after(before).await;
        assert_eq!(kinds.len(), 2, "{kinds:?}");
        assert_eq!(
            kinds[1],
            EventKind::GrantRevoked(GrantRevoked {
                grant: granted.grant.record.id,
                item: bobs,
                area: QualifiedArea::parse("default:billing").unwrap(),
                from: env.alice.actor.member,
                to: env.bob.actor.member,
                cause: GrantEnd::GranteeLeft,
                by: None,
            })
        );
    }

    #[tokio::test]
    async fn a_failed_commit_releases_nothing_and_wakes_nobody() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#1").await;
        claim(&env, &env.bob, item, &[]).await;
        let calls = env.fakes.notifier.calls().len();
        let before = env.events().await.len();
        env.fakes.store.fail_next_commit();
        let error = Release::new(&env.deps)
            .execute(&env.bob.actor, item)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "internal");
        assert_eq!(env.events().await.len(), before);
        assert_eq!(env.fakes.notifier.calls().len(), calls);
        assert_eq!(status(&env, item).await, ItemStatus::Claimed);
    }
}
