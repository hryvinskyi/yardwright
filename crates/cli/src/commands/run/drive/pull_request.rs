//! The pull request of a run: brought to its end on the forge, and handed over to its person.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use yw_run::State;
use yw_run_local::{Agents, Checker, Environment, Executors, GhForge, Publisher};

use super::super::super::agents::run_variable;
use super::super::super::journal::record::{
    Destination, PendingCode, PendingNotice, PublicationPending, Record,
};
use super::super::super::plugged_in::{lenders, unusable};
use super::super::answer_note::put_answer;
use super::super::destination::{GH, changed_destination};
use super::super::policy::verify_active_policy;
use super::super::saved::checkpoint;
use super::super::tree::confirm_slot;
use super::super::{handoff, publication};
use super::Stretch;
use crate::failure::Failure;

/// Goes on with a pull request that is on its way out.
pub(super) async fn publish(stretch: &Stretch<'_>, record: &mut Record) -> Result<(), Failure> {
    let Stretch {
        connection,
        journal,
        settings,
        caller,
        ctx,
        deadline,
        ..
    } = *stretch;
    let (stop, trees) = (&caller.stop, &stretch.trees);
    if *record.progress.run.state() == State::Publishing
        && let Some(attempt) = &record.publication
    {
        let target = &attempt.target;
        if let Some(saved) = record.goes_to() {
            if !saved.matches(&target.repository, target.base.as_str()) {
                return Err(changed_destination(record.progress.run.key()));
            }
        } else {
            // The old attempt identifies where publication began, even if a rebase clears it.
            record.destination = Some(Destination::new(&target.repository, target.base.as_str()));
            checkpoint(journal, record)?;
        }
        confirm_slot(connection, ctx, record).await?;
        caller.begun();
        let forge = GhForge::for_base(Path::new(GH), trees, &settings.base)
            .map_err(publication::forge_failure)?
            .with_budget(deadline, Arc::clone(stop));
        let checkout = record.checkout.clone();
        let pinned = record.policy.clone();
        let pipeline = record.progress.run.pipeline().clone();
        let policy_check = || {
            let pinned = pinned
                .as_ref()
                .ok_or_else(|| "the recorded publication policy is missing".to_owned())?;
            verify_active_policy(&checkout, pinned, &pipeline, ctx)
        };
        let publisher = Publisher::new(trees, &forge).with_policy_check(&policy_check);
        let locations = ctx.locations().ok();
        let own = |name: &str| run_variable(ctx, locations.as_ref(), name);
        let lenders = lenders(settings, trees, &|name| ctx.var(name))
            .map_err(|refused| unusable(&refused))?;
        let records = journal.records();
        let executors = Executors::new(settings, &lenders, trees, &records);
        let checker = Checker::new(
            Environment::new(&own, &settings.variables),
            Agents::GRACE,
            Arc::clone(stop),
        )
        .with_executors(&executors);
        publication::advance(
            connection,
            journal,
            record,
            &publication::Advance {
                trees,
                forge: &forge,
                publisher: &publisher,
                settings,
                checker: &checker,
                stop,
            },
        )
        .await?;
    }
    Ok(())
}

/// Tells the pull request's person and the item that it is there, or writes down that this is still
/// to be done when no time is left for it.
pub(super) async fn hand_over(stretch: &Stretch<'_>, record: &mut Record) -> Result<(), Failure> {
    let Stretch {
        connection,
        journal,
        caller,
        deadline,
        ..
    } = *stretch;
    let stop = &caller.stop;
    let forge =
        GhForge::new(Path::new(GH), &record.checkout).with_budget(deadline, Arc::clone(stop));
    if stop.load(Ordering::Relaxed) || Instant::now() >= deadline {
        if record.pending.is_none()
            && (!handoff::handoffs_complete(record) || handoff::label_pending(record))
        {
            record.pending = Some(PublicationPending::Notice(PendingNotice::new(
                PendingCode::HandoffInterrupted,
            )));
            checkpoint(journal, record)?;
        }
    } else {
        put_answer(connection, journal, record).await?;
        handoff::handoff(connection, journal, record, &forge).await?;
    }
    Ok(())
}
