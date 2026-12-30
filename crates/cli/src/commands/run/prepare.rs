//! What a run needs before its first agent: a tree, a branch it may push, and its claim.

use yw_client::api::ClaimOutcome;
use yw_domain::radar::BranchName;
use yw_run::{Failure as RunFailure, Step};
use yw_run_local::{RunSettings, StartBranch, TreeError, TreeStart, Trees, branch_for};

use super::super::journal::Journal;
use super::super::journal::record::{Beginning, PullThen, Record};
use super::super::order::{Carrying, Refusal, places};
use super::claims::{begin_claim, claim_on, held_already, remember_claim, unclaimed};
use super::layout::runs_root;
use super::passing::have_in_pull;
use super::saved::checkpoint;
use super::start::from_pull::MOVED;
use super::stepping::broken;
use super::tree::{owned_tree, standalone_tree};
use crate::commands::check::push::{PushedTo, check_push};
use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};

/// The run's tree, a branch the member may push, and its claim; the step that says how that went.
pub(super) async fn prepare(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
    settings: &RunSettings,
    order: Option<&Carrying>,
    ctx: &Context,
) -> Result<Step, Failure> {
    let then = record.beginning.clone().map(|Beginning::Pull(then)| then);
    // Whoever ordered the run reads why it did not begin in the browser, where it has no log.
    let refused = |failure: &Failure| match order {
        Some(order) => order.because(Refusal::of(failure, &places(ctx))),
        None if then.is_some() => println!("{}", failure.message),
        None => {}
    };
    let run = &record.progress.run;
    let path = runs_root(&record.checkout).join(run.key().as_str());
    let place = if let Some(place) = record.preparing_tree.clone() {
        owned_tree(record, &place.tree, ctx)?;
        if record.lease.is_some() && !place.tree.is_dir() {
            return Ok(broken("the run's prepared worktree is missing".to_owned()));
        }
        place
    } else {
        if record.lease.is_none() && (standalone_tree(record, &path).is_err() || path.exists()) {
            return Ok(broken(
                "the run's worktree location is unavailable".to_owned(),
            ));
        }
        let planned = |start: &TreeStart<'_>| match &record.lease {
            Some(lease) => trees.use_prepared(&lease.path, start),
            None => trees.reserve(run.key(), start),
        };
        let made = match &then {
            Some(then) => trees
                .bring_commit(&settings.base, &then.reference(), &then.asked.head)
                .and_then(|()| planned(&in_the_pull(settings, then))),
            None => branch_for(
                &connection.me.member.handle,
                settings.branch_prefix.as_ref(),
                &run.item().to_string(),
                "work",
            )
            .map_err(TreeError::from)
            .and_then(|branch| planned(&from_the_base(settings, &branch))),
        };
        let place = match made {
            Ok(place) => place,
            Err(error) => {
                tracing::debug!(%error, "the assigned tree could not be made");
                return Ok(match not_had(&error) {
                    Some(failure) => {
                        refused(&failure);
                        broken(error.diagnostic().into_owned())
                    }
                    None => broken("its tree could not be made".to_owned()),
                });
            }
        };
        record.preparing_tree = Some(place.clone());
        checkpoint(journal, record)?;
        place
    };
    if record.lease.is_none() {
        standalone_tree(record, &place.tree)?;
        let start = match &then {
            Some(then) => in_the_pull(settings, then),
            None => from_the_base(settings, &place.branch),
        };
        if let Err(error) = trees.materialize(&place, &start) {
            tracing::debug!(%error, "the planned worktree could not be verified");
            if let Some(failure) = not_had(&error) {
                refused(&failure);
                return Ok(broken(error.diagnostic().into_owned()));
            }
            return Ok(Step::Failed(RunFailure::WorkChanged(
                "the reserved tree could not be created or verified".to_owned(),
            )));
        }
    }
    // The push of a run runs no hook among its tree's files, so yw's own check of the push is
    // made here, before anything is claimed.
    let at = place.from.as_ref();
    let push = format!(
        "refs/heads/{0} {1} refs/heads/{0} {1}\n",
        place.branch,
        at.map_or_else(|| "0".repeat(40), ToString::to_string)
    );
    let remote = match trees.remote_of(&settings.base) {
        Ok(remote) => remote,
        Err(error) => {
            tracing::debug!(%error, "the push remote could not be found");
            return Ok(broken("its remote could not be found".to_owned()));
        }
    };
    let to = PushedTo {
        remote: Some(&remote),
        url: None,
    };
    if let Err(refusal) = check_push(&push, to, ctx).await {
        refused(&refusal);
        tracing::debug!(code = refusal.code, "the branch cannot be pushed");
        return Ok(broken("its branch cannot be pushed".to_owned()));
    }
    if let Some(then) = &then {
        let had = have_in_pull(connection, journal, record, then, &place).await;
        return Ok(match had {
            Ok(()) => Step::AssignedIn {
                place,
                pull: then.pull.clone(),
            },
            Err(failure) => {
                tracing::debug!(code = failure.code, "the item is not the run's");
                refused(&failure);
                broken("the item could not be claimed".to_owned())
            }
        });
    }
    // A run that goes on may have its claim already, by an answer that never arrived.
    let begins = order.is_some_and(Carrying::begins);
    if begins && let Err(failure) = unclaimed(connection, record.item()).await {
        refused(&failure);
        return Ok(broken("the item could not be claimed".to_owned()));
    }
    let session = begin_claim(connection, journal, record).await?;
    let step = match claim_on(connection, record, &place.branch, session).await {
        Ok(claimed) => {
            let is_new = claimed.outcome == ClaimOutcome::New;
            match remember_claim(connection, record, claimed).await {
                Ok(()) if begins && !is_new => {
                    refused(&held_already());
                    broken("the item was claimed meanwhile".to_owned())
                }
                Ok(()) => Step::Assigned(place),
                Err(failure) => {
                    tracing::debug!(code = failure.code, "the claim could not be recorded");
                    broken("the claim could not be recorded".to_owned())
                }
            }
        }
        Err(failure) => {
            tracing::debug!(code = failure.code, "the item could not be claimed");
            refused(&failure);
            broken("the item could not be claimed".to_owned())
        }
    };
    Ok(step)
}

/// The start of a run on a new branch `name`, from the base of its settings.
fn from_the_base<'a>(settings: &'a RunSettings, name: &'a BranchName) -> TreeStart<'a> {
    TreeStart {
        base: &settings.base,
        branch: StartBranch::Free { name, from: None },
    }
}

/// The start of a run that goes on in the pull request `then`.
fn in_the_pull<'a>(settings: &'a RunSettings, then: &'a PullThen) -> TreeStart<'a> {
    TreeStart {
        base: &settings.base,
        branch: then.start(),
    }
}

/// Why a run cannot have the branch it is to work on, for its person to act on; none for any other
/// failure of git. Only the person at the machine is told of a worktree, or of a branch beside that one.
fn not_had(error: &TreeError) -> Option<Failure> {
    let (code, more) = match error {
        TreeError::OpenElsewhere { .. } => (
            "run_branch_open_elsewhere",
            "Leave the branch there and start again.",
        ),
        TreeError::HasOwnCommits { .. } => (
            "run_branch_has_own_commits",
            "Push them or take them off the branch, and start again.",
        ),
        TreeError::Moved { .. } => {
            let why = format!("The pull request has changed: {error}; look at it again.");
            return Some(Failure::refused(MOVED, why.clone()).telling(why));
        }
        TreeError::NameTaken { .. } => (
            "run_branch_taken",
            "Rename or remove that one and start again.",
        ),
        TreeError::NotRun(_)
        | TreeError::NotMoved(_)
        | TreeError::NotPutBack { .. }
        | TreeError::Refused { .. }
        | TreeError::Commit(_)
        | TreeError::Branch(_)
        | TreeError::NotBeside(_)
        | TreeError::Conflict(_)
        | TreeError::NoNameLeft(_)
        | TreeError::NotIgnored { .. }
        | TreeError::Committed { .. }
        | TreeError::WouldRewrite(_)
        | TreeError::WorkChanged(_)
        | TreeError::InTheWay(_)
        | TreeError::NotAsCommitted(_)
        | TreeError::NotUndone { .. }
        | TreeError::Unreadable(_)
        | TreeError::RemoteOutOfTime
        | TreeError::RemoteStopped => return None,
    };
    let refused = Failure::refused(code, sentence(&error.to_string()));
    Some(
        refused
            .telling(sentence(&error.diagnostic()))
            .followed_by(more),
    )
}

#[cfg(test)]
#[path = "prepare_tests.rs"]
mod tests;
