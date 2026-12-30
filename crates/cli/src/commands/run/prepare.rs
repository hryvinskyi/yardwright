//! What a run needs before its first agent: a tree, a branch it may push, and its claim.

use yw_client::api::ClaimOutcome;
use yw_domain::radar::BranchName;
use yw_run::{Failure as RunFailure, Step};
use yw_run_local::{RunSettings, StartBranch, TreeError, TreeStart, Trees, branch_for};

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::super::order::{Carrying, Refusal, places};
use super::claims::{begin_claim, claim_on, held_already, remember_claim, unclaimed};
use super::layout::runs_root;
use super::saved::checkpoint;
use super::stepping::broken;
use super::tree::{owned_tree, standalone_tree};
use crate::commands::check::push::{PushedTo, check_push};
use crate::context::{Connection, Context};
use crate::failure::Failure;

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
        let made = branch_for(
            &connection.me.member.handle,
            settings.branch_prefix.as_ref(),
            &run.item().to_string(),
            "work",
        )
        .map_err(TreeError::from)
        .and_then(|branch| {
            let start = from_the_base(settings, &branch);
            match &record.lease {
                Some(lease) => trees.use_prepared(&lease.path, &start),
                None => trees.reserve(run.key(), &start),
            }
        });
        let place = match made {
            Ok(place) => place,
            Err(error) => {
                tracing::debug!(%error, "the assigned tree could not be made");
                return Ok(broken("its tree could not be made".to_owned()));
            }
        };
        record.preparing_tree = Some(place.clone());
        checkpoint(journal, record)?;
        place
    };
    if record.lease.is_none() {
        standalone_tree(record, &place.tree)?;
        if let Err(error) = trees.materialize(&place, &from_the_base(settings, &place.branch)) {
            tracing::debug!(%error, "the planned worktree could not be verified");
            return Ok(Step::Failed(RunFailure::WorkChanged(
                "the reserved tree could not be created or verified".to_owned(),
            )));
        }
    }
    // The push of a run runs no hook among its tree's files, so yw's own check of the push is
    // made here, before anything is claimed.
    let push = format!(
        "refs/heads/{0} {1} refs/heads/{0} {1}\n",
        place.branch,
        "0".repeat(40)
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
    // Whoever ordered the run reads why it did not begin in the browser, where it has no log.
    let refused = |failure: &Failure| {
        if let Some(order) = order {
            order.because(Refusal::of(failure, &places(ctx)));
        }
    };
    if let Err(refusal) = check_push(&push, to, ctx).await {
        refused(&refusal);
        tracing::debug!(code = refusal.code, "the branch cannot be pushed");
        return Ok(broken("its branch cannot be pushed".to_owned()));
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
