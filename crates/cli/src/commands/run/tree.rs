//! The tree a run works in: one of the pool that it holds, or one of its own, and giving it back.

use std::fs;
use std::path::Path;
use std::time::Instant;

use yw_client::git_dirs::GitDirs;
use yw_client::paths::same_dir;
use yw_client::worktree_pool::{marker_file, read_settings};
use yw_run::{Run, Workplace};
use yw_run_local::{Stage, StageEvent, StageResult, Trees, WorktreeMode};

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::super::lease::Lease;
use super::cleaning::clean_up_after;
use super::layout::{run_trees, runs_root};
use super::saved::{begin_stage, checkpoint};
use crate::context::{Connection, Context};
use crate::failure::Failure;

pub(super) fn pooled(record: &Record) -> bool {
    record
        .policy
        .as_ref()
        .is_some_and(|policy| policy.settings.worktree == WorktreeMode::Pool)
}

pub(super) fn missing_lease() -> Failure {
    Failure::refused(
        "run_lease_missing",
        "The original pool hold cannot be verified. No worktree was changed. Check yw worktree list.",
    )
}

pub(super) async fn take_slot(
    connection: &Connection,
    ctx: &Context,
    journal: &Journal,
    record: &mut Record,
    deadline: Instant,
) -> Result<(), Failure> {
    if !connection
        .client
        .run_pool_supported()
        .await
        .map_err(|error| connection.failed(error))?
    {
        return Err(Failure::refused(
            "run_pool_unsupported",
            "Upgrade the yw server to one that supports run claims before taking a worktree.",
        ));
    }
    let key = record.progress.run.key();
    let session = connection.register("cli", key.as_str(), false).await?;
    if record
        .claim_session
        .is_some_and(|original| original != session.session_id)
    {
        return Err(missing_lease());
    }
    connection.state.remember_session(&session).map_err(|_| {
        Failure::config(
            "run_session_unwritable",
            "The run's session could not be saved.",
        )
    })?;
    record.claim_session = Some(session.session_id);
    checkpoint(journal, record)?;
    let lease = Lease::take(
        connection,
        ctx,
        &record.checkout,
        session.session_id,
        record.item(),
        key,
        deadline,
    )
    .await?;
    record.lease = Some(lease);
    if let Err(error) = checkpoint(journal, record) {
        if let Some(lease) = &record.lease {
            lease.release(connection, &run_trees(record), ctx).await?;
        }
        return Err(error);
    }
    Ok(())
}

pub(super) async fn confirm_slot(
    connection: &Connection,
    ctx: &Context,
    record: &Record,
) -> Result<(), Failure> {
    if pooled(record) {
        let lease = record.lease.as_ref().ok_or_else(missing_lease)?;
        if Some(lease.session) != record.claim_session {
            return Err(missing_lease());
        }
        if let Some(place) = record
            .progress
            .run
            .workplace()
            .or(record.preparing_tree.as_ref())
        {
            owned_tree(record, &place.tree, ctx)?;
        }
        lease.confirm(connection, ctx).await?;
    }
    Ok(())
}

pub(super) fn owned_tree(record: &Record, path: &Path, ctx: &Context) -> Result<(), Failure> {
    if !pooled(record) && record.lease.is_none() {
        return standalone_tree(record, path);
    }
    let lease = record.lease.as_ref().ok_or_else(missing_lease)?;
    if !pooled(record) || lease.path != path || Some(lease.session) != record.claim_session {
        return Err(missing_lease());
    }
    lease.check_local(&record.checkout, ctx)
}

pub(super) async fn release_tree(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
    ctx: &Context,
) -> Result<(), Failure> {
    if !pooled(record) {
        if record.lease.is_some() {
            return Err(missing_lease());
        }
        return remove_tree(connection, trees, journal, record, ctx).await;
    }
    if keep_worktree(&record.progress.run) || record.lease.is_none() {
        return Ok(());
    }
    record.cleanup_pending = true;
    let (stage, started) = begin_stage(journal, record, Stage::Cleanup)?;
    let lease = record.lease.as_ref().ok_or_else(missing_lease)?;
    if record.claim_session != Some(lease.session) {
        return Err(missing_lease());
    }
    let run = &record.progress.run;
    // Work that is not taken up after all may have been brought into another slot than the run's last.
    let held = run
        .workplace()
        .or(record.preparing_tree.as_ref())
        .map(|place| Workplace {
            tree: lease.path.clone(),
            ..place.clone()
        });
    if let Some(held) = held {
        clean_up_after(&held.tree, connection, trees, journal, record, ctx).await;
        if let Err(error) = trees.let_go_of_branch(&held) {
            tracing::debug!(%error, "the slot given back is not taken off the run's branch");
        }
    }
    let released = lease.release(connection, trees, ctx).await;
    let result = if released.is_ok() {
        StageResult::Passed
    } else {
        StageResult::Pending
    };
    record.stage(StageEvent::Finished(
        stage.finished(started.elapsed(), result),
    ));
    if released.is_ok() {
        record.lease = None;
        record.preparing_tree = None;
        record.cleanup_pending = false;
    }
    checkpoint(journal, record)?;
    released
}

async fn remove_tree(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
    ctx: &Context,
) -> Result<(), Failure> {
    let run = &record.progress.run;
    if let Some(path) = run
        .workplace()
        .or(record.preparing_tree.as_ref())
        .filter(|place| !keep_worktree(run) && place.tree.exists())
        .map(|place| place.tree.clone())
    {
        if !record.cleanup_pending {
            record.cleanup_pending = true;
            checkpoint(journal, record)?;
        }
        standalone_tree(record, &path)?;
        let (stage, started) = begin_stage(journal, record, Stage::Cleanup)?;
        clean_up_after(&path, connection, trees, journal, record, ctx).await;
        // Git keeps a tree in which it finds a file that it does not ignore.
        let removed = trees
            .clear_before_removal(&path)
            .and_then(|()| trees.remove(&path))
            .inspect_err(|error| tracing::debug!(%error, "the run's tree could not be removed"))
            .is_ok();
        let result = if removed {
            StageResult::Passed
        } else {
            StageResult::Pending
        };
        record.stage(StageEvent::Finished(
            stage.finished(started.elapsed(), result),
        ));
        if !removed {
            checkpoint(journal, record)?;
            journal.note("cleanup_pending");
            return Err(Failure::refused(
                "run_cleanup_pending",
                "The tree could not be removed. Resume the run to retry cleanup.",
            ));
        }
    }
    if record.cleanup_pending {
        record.cleanup_pending = false;
        record.preparing_tree = None;
        checkpoint(journal, record)?;
    }
    Ok(())
}

/// A separate run only changes or removes a linked tree at its own reserved path.
pub(super) fn standalone_tree(record: &Record, path: &Path) -> Result<(), Failure> {
    if pooled(record) {
        return Err(missing_lease());
    }
    if path != runs_root(&record.checkout).join(record.progress.run.key().as_str()) {
        return Err(unowned_tree());
    }
    linked_tree(record, path)
}

fn unowned_tree() -> Failure {
    Failure::refused(
        "run_tree_unowned",
        "The run cannot prove ownership of its standalone worktree. The tree was kept.",
    )
}

/// What is at a path that runs of the checkout reserve is a linked tree of that checkout which no
/// pool has, or nothing.
pub(super) fn linked_tree(record: &Record, path: &Path) -> Result<(), Failure> {
    let invalid = unowned_tree;
    let root = runs_root(&record.checkout);
    if path.parent() != Some(root.as_path())
        || [root.as_path(), path]
            .iter()
            .any(|entry| fs::symlink_metadata(entry).is_ok_and(|metadata| metadata.is_symlink()))
    {
        return Err(invalid());
    }
    let checkout = GitDirs::at(&record.checkout).ok_or_else(invalid)?;
    if let Ok(Some(pool)) = read_settings(&checkout, &record.checkout)
        && pool.names().iter().any(|name| {
            let slot = pool.path_of(name);
            slot == path || same_dir(&slot, path)
        })
    {
        return Err(invalid());
    }
    if path.exists() {
        let tree = GitDirs::at(path).ok_or_else(invalid)?;
        if !tree.is_linked() || !checkout.same_repository(&tree) || marker_file(&tree).exists() {
            return Err(invalid());
        }
    }
    Ok(())
}

pub(super) fn keep_worktree(run: &Run) -> bool {
    run.tree_changed()
}
