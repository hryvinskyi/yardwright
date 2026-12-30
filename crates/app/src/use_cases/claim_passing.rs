//! A claim in review passes to a run that goes on in its pull request, and comes back when the run
//! ends with nothing published.

use std::collections::BTreeSet;
use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::claim::{
    AskingRun, Claim, ClaimRefused, Passed, TakeOn, TakeOnRefused, decide_pass_back, decide_take_on,
};
use yw_domain::event::{ClaimOwner, ClaimPassed, EventKind, Renewed};
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_domain::review::DropRefused;
use yw_domain::run::RunKey;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, RunOrderRefused};
use crate::named::{ItemName, NamedClaim, Names, refuse};
use crate::ports::{Clock, EventNotifier, IdGen, Store};
use crate::records::ItemRecord;
use crate::use_cases::common::{existing_item, own_session};
use crate::use_cases::radar::Radar;
use crate::use_cases::run_claim::{is_session_of, owns_another, works_in_pool};
use crate::work::Work;

/// A run that asks for its member's claim on an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeOnInput {
    /// The item, by local id.
    pub item: ItemId,
    /// The run.
    pub run: RunKey,
    /// The session of the run, which its label names.
    pub session: SessionId,
    /// Whether the run works in a tree of a pool, which its session then holds for the item.
    pub in_pool: bool,
    /// The claim as the member saw it.
    pub seen: TakeOn,
}

/// A run that ended and gives its member's claim back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassBackInput {
    /// The item, by local id.
    pub item: ItemId,
    /// The run.
    pub run: RunKey,
    /// When the claim it took on began.
    pub claimed_at: OffsetDateTime,
}

/// A claim that was to pass, as it stands now, with its item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassedClaim {
    /// The claim and its holder's handle.
    pub claim: NamedClaim,
    /// The item.
    pub item: ItemName,
}

/// Passes a member's claim to a run of theirs that goes on in its pull request, and back.
pub struct ClaimPassing {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
    ref_schemes: Arc<RefSchemeRegistry>,
}

impl ClaimPassing {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
            ref_schemes: deps.ref_schemes.clone(),
        }
    }

    /// Passes the caller's claim, in review, to a run of theirs, which renews it in its own session
    /// and owns it when it works in a pool; [`decide_take_on`] says when. A run that asks again for
    /// the claim it took on is answered with it, and nothing changes.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item or
    /// session; [`AppError::RunSessionMismatch`] and [`AppError::RunWorktreeRequired`] when the run
    /// does not work the way it says; [`AppError::HolderOnly`] when nobody or another member holds
    /// the item; [`AppError::Claim`] when a run owns the claim or this run owns another one;
    /// [`AppError::DropPr`] when the claim did not record the pull request;
    /// [`AppError::RunClaimChanged`] when the claim is not as the member saw it;
    /// [`AppError::RunOrder`] when another run of theirs is at work on the item or waits with that pull
    /// request; [`AppError::StoredSettings`] and [`AppError::Store`] when what is stored cannot be read.
    pub async fn take_on(
        &self,
        actor: &Actor,
        input: TakeOnInput,
    ) -> Result<PassedClaim, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let project = actor.project;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let session = own_session(&mut work, actor, input.session).await?;
        let item = existing_item(&mut work, input.item).await?;
        let run = input.run.as_str();
        if input.in_pool {
            works_in_pool(&mut work, &session, run, item.id, now).await?;
            if owns_another(&work.claims(project).await?, &session, run, item.id) {
                return Err(refuse(&mut work, ClaimRefused::RunConflict).await);
            }
        } else {
            is_session_of(&session, run)?;
        }
        let current = work.claim(project, item.id).await?;
        let runs = work
            .runs_on_items(project, &BTreeSet::from([item.id]))
            .await?;
        let asking = AskingRun {
            run: input.run,
            member: actor.member,
            session: session.id,
            host: session.host,
            in_pool: input.in_pool,
        };
        match decide_take_on(current.as_ref(), &runs, &asking, &input.seen, now) {
            Ok(passed) => {
                let event = if asking.in_pool {
                    EventKind::ClaimPassed(ClaimPassed {
                        item: item.id,
                        member: actor.member,
                        run: asking.run,
                        to: ClaimOwner::Run,
                    })
                } else {
                    renewed(&passed.claim)
                };
                self.keep(work, &item, passed, now, event).await
            }
            Err(reason) => Err(refused(&mut work, reason).await),
        }
    }

    /// Gives the claim a run took on back to the caller, who holds it as before the run. A claim the
    /// run owns no more, because it was given back or another run took it on since, stays as it is.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item;
    /// [`AppError::HolderOnly`] when another member holds the item, or nobody under that claim any
    /// more; [`AppError::StoredSettings`] and [`AppError::Store`] when what is stored cannot be read.
    pub async fn pass_back(
        &self,
        actor: &Actor,
        input: PassBackInput,
    ) -> Result<PassedClaim, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let item = existing_item(&mut work, input.item).await?;
        let current = work.claim(actor.project, item.id).await?;
        let member = actor.member;
        match decide_pass_back(current.as_ref(), member, &input.run, input.claimed_at) {
            Ok(passed) => {
                let event = EventKind::ClaimPassed(ClaimPassed {
                    item: item.id,
                    member,
                    run: input.run,
                    to: ClaimOwner::Member,
                });
                self.keep(work, &item, passed, now, event).await
            }
            Err(reason) => Err(refuse(&mut work, reason).await),
        }
    }

    /// Stores the claim and logs `event` when it passed now, and answers it as it stands. What it
    /// overlaps with is derived again: whether two claims of one member can overlap depends on whether
    /// a run owns one of them.
    async fn keep(
        &self,
        mut work: Work,
        item: &ItemRecord,
        passed: Passed,
        now: OffsetDateTime,
        event: EventKind,
    ) -> Result<PassedClaim, AppError> {
        if passed.changed {
            let project = work.project_id();
            work.save_claim(project, &passed.claim).await?;
            work.record(now, event).await?;
            let settings = work.project_settings(&self.hot_rules).await?;
            let radar = Radar {
                ids: &*self.ids,
                schemes: &self.ref_schemes,
                settings: &settings,
                now,
            };
            radar.refresh_item(&mut work, item.id).await?;
        }
        let answer = PassedClaim {
            claim: Names::load(&mut work).await?.claim(passed.claim)?,
            item: ItemName::of(item, &self.ref_schemes),
        };
        if passed.changed {
            work.commit(&*self.notifier).await?;
        }
        Ok(answer)
    }
}

/// A claim that a run without a pool renewed for its member.
fn renewed(claim: &Claim) -> EventKind {
    EventKind::Renewed(Renewed {
        item: claim.item,
        member: claim.member,
        session: claim.session,
        host: claim.host.clone(),
        areas: claim.areas.iter().cloned().collect(),
    })
}

/// The refusal in the words the same fact is refused with elsewhere.
async fn refused(work: &mut Work, reason: TakeOnRefused) -> AppError {
    match reason {
        TakeOnRefused::HolderOnly(reason) => refuse(work, reason).await,
        TakeOnRefused::OwnedByRun => refuse(work, ClaimRefused::RunConflict).await,
        TakeOnRefused::NotRecorded { pull } => {
            refuse(work, DropRefused::NotRecorded { pr: pull }).await
        }
        TakeOnRefused::Changed => AppError::RunClaimChanged,
        TakeOnRefused::WaitsThere { pull, run, machine } => RunOrderRefused::WaitsThere {
            run,
            host: machine.map(|machine| machine.host),
            pull,
        }
        .into(),
        TakeOnRefused::AtWork { run, machine } => RunOrderRefused::AtWork {
            run,
            host: machine.map(|machine| machine.host),
        }
        .into(),
    }
}

#[cfg(test)]
#[path = "claim_passing_tests.rs"]
mod tests;
