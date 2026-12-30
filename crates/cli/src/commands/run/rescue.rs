//! What is saved of the work of a run that ended without a pull request.

use yw_domain::review::PrRef;
use yw_run::commit_message;
use yw_run_local::{Stage, StageEvent, StageResult, Trees};

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::account::issue_numbers;
use super::saved::{begin_stage, checkpoint};
use super::tree::{keep_worktree, missing_lease, owned_tree, pooled};
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// Commits what an ended run left uncommitted in its tree, unless the tree itself is kept.
pub(super) async fn rescue_work(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
    ctx: &Context,
) -> Result<(), Failure> {
    if (record.preparing_tree.is_some() || record.lease.is_some())
        && !keep_worktree(&record.progress.run)
        && !record.cleanup_pending
    {
        record.cleanup_pending = true;
        checkpoint(journal, record)?;
    }
    let run = &record.progress.run;
    if let Some(place) = run
        .workplace()
        .filter(|place| !record.told && !keep_worktree(run) && place.tree.exists())
        .cloned()
        && can_rescue_ending_tree(connection, ctx, record).await?
    {
        record.cleanup_pending = true;
        checkpoint(journal, record)?;
        owned_tree(record, &place.tree, ctx)?;
        let issues = if let Some(policy) = &record.policy
            && policy.settings.refs
            && !trees.is_at(&place.tree, place.start()).unwrap_or_default()
        {
            rescue_issues(record)
        } else {
            Vec::new()
        };
        let message = commit_message("Work left when the run ended", &issues);
        let (stage, started) = begin_stage(journal, record, Stage::Rescuing)?;
        let saved = trees.rescue(&place, &message).is_ok();
        let result = if saved {
            StageResult::Passed
        } else {
            StageResult::Pending
        };
        record.stage(StageEvent::Finished(
            stage.finished(started.elapsed(), result),
        ));
        checkpoint(journal, record)?;
        if !saved {
            journal.note("rescue_pending");
            return Err(Failure::refused(
                "run_rescue_pending",
                "The work left could not be committed. The tree is still available.",
            ));
        }
    }
    Ok(())
}

fn rescue_issues(record: &Record) -> Vec<u64> {
    if let Some(destination) = &record.destination {
        return issue_numbers(record, false, &destination.repository).unwrap_or_default();
    }

    // Work that reached implementation with references enabled was checked against its
    // recorded primary issue. Without that proof, rescue the files without issue trailers.
    if record
        .stages
        .iter()
        .any(|metric| metric.stage == Stage::Implementing)
        && let Some(reference) = record.primary.as_ref().and_then(|link| link.issue.as_ref())
        && reference.scheme() == "gh"
        && let Ok(issue) = PrRef::parse(reference.value())
    {
        return issue_numbers(record, false, issue.repo_path()).unwrap_or_default();
    }
    Vec::new()
}

/// Whether the tree of a run that ends is still the run's to change.
pub(super) async fn can_rescue_ending_tree(
    connection: &Connection,
    ctx: &Context,
    record: &Record,
) -> Result<bool, Failure> {
    if !pooled(record) {
        return Ok(true);
    }
    let lease = record.lease.as_ref().ok_or_else(missing_lease)?;
    if record.claim_session != Some(lease.session) {
        return Err(missing_lease());
    }
    lease.confirm_if_present(connection, ctx).await
}
