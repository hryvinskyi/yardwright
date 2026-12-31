//! What is made ready before the work of a run goes on: the time it has, and the pool's tree it works in.

use std::sync::Arc;
use std::time::{Duration, Instant};

use yw_run::{PublicationPhase, State};
use yw_run_local::WorktreeMode;

use super::super::super::journal::Journal;
use super::super::super::journal::record::Record;
use super::super::super::lease::{Lease, UNHEARD_LIMIT, Watch};
use super::super::ci;
use super::super::saved::checkpoint;
use super::super::stepping::{limit_reached, settle};
use super::super::tree::{confirm_slot, take_slot};
use super::Stretch;
use crate::failure::Failure;

/// Ends a run that has published nothing and has spent one of its limits.
pub(super) fn end_at_a_limit(journal: &Journal, record: &mut Record) -> Result<(), Failure> {
    if record.publication.is_none()
        && let Some(limit) = record.progress.run.limit_before_work()
    {
        record.progress.run = settle(&record.progress.run, limit_reached(limit));
        record.told = false;
        checkpoint(journal, record)?;
    }
    Ok(())
}

/// Now, and when the time the run may still work is over.
pub(in super::super) fn time_for(record: &Record) -> Result<(Instant, Instant), Failure> {
    let remaining = Duration::try_from(
        record
            .progress
            .run
            .limits()
            .time_left(record.progress.run.spent()),
    )
    .unwrap_or_default();
    let began = Instant::now();
    // Give reconciliation time to observe an earlier write. An exhausted
    // run stops at the publication guard before initiating any new one.
    let budget = if record.publication.as_ref().is_some_and(|attempt| {
        remaining.is_zero()
            || attempt.published_in().is_some()
            || attempt.phase == PublicationPhase::Create
    }) {
        remaining.max(Duration::from_secs(120))
    } else {
        remaining
    };
    let deadline = began
        .checked_add(budget)
        .ok_or_else(|| Failure::config("invalid_run_time", "The run time is too large."))?;
    Ok((began, deadline))
}

/// Takes a tree of the pool for a run that is to work in one and has none.
pub(super) async fn take_a_slot(stretch: &Stretch<'_>, record: &mut Record) -> Result<(), Failure> {
    let Stretch {
        connection,
        journal,
        settings,
        ctx,
        deadline,
        ..
    } = *stretch;
    if settings.worktree == WorktreeMode::Pool
        && *record.progress.run.state() == State::Preparing
        && record.progress.run.workplace().is_none()
        && record.lease.is_none()
    {
        take_slot(connection, ctx, journal, record, deadline).await?;
    }
    Ok(())
}

/// Watches over the hold on the pool's tree for as long as the work needs it. None when it needs no
/// tree of the pool.
pub(super) async fn watch_the_slot(
    stretch: &Stretch<'_>,
    record: &Record,
) -> Result<Option<Watch>, Failure> {
    let Stretch {
        connection,
        journal,
        caller,
        ctx,
        ..
    } = *stretch;
    let watch = |lease: &Lease| {
        let stop = Arc::clone(&caller.stop);
        let has_work = record.progress.run.pipeline().has_work();
        lease.watch(connection, ctx, stop, journal, has_work, UNHEARD_LIMIT)
    };
    Ok(match &record.lease {
        Some(lease) if record.progress.run.state().is_working() => {
            confirm_slot(connection, ctx, record).await?;
            Some(watch(lease)?)
        }
        // The forge's checks can be waited for without the tree.
        Some(lease) if ci::due(record) && lease.confirm_if_present(connection, ctx).await? => {
            Some(watch(lease)?)
        }
        _ => None,
    })
}
