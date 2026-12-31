//! What a run needs before its first agent: a tree, a branch it may push, and its claim.

use time::OffsetDateTime;

use yw_client::api::ClaimOutcome;
use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_run::{Failure as RunFailure, StartCommit, Step};
use yw_run_local::{RunSettings, StartBranch, TreeError, TreeStart, Trees, branch_for};

use super::super::journal::Journal;
use super::super::journal::record::{Beginning, Record};
use super::super::order::{Carrying, Refusal, places};
use super::claims::{begin_claim, claim_on, held_already, remember_claim, unclaimed};
use super::layout::runs_root;
use super::passing::have_in_pull;
use super::saved::checkpoint;
use super::start::from_pull::MOVED;
use super::start::may_take_its_base;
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
    let then = record.begins_in().cloned();
    let beginning = record.beginning.clone();
    let has_chosen_name = record.branch.is_some();
    let is_as_chosen = beginning.is_some() || has_chosen_name;
    // Whoever ordered the run reads why it did not begin in the browser, where it has no log.
    let tell = |failure: &Failure| match order {
        Some(order) => order.because(Refusal::of(failure, &places(ctx))),
        None => println!("{}", failure.message),
    };
    let refused = |failure: &Failure| {
        if order.is_some() || is_as_chosen {
            tell(failure);
        }
    };
    // Its base can have got other work since the run was asked for.
    if let Err(failure) = may_take_its_base(record, journal) {
        tell(&failure);
        return Ok(broken(failure.message));
    }
    let begins_at = beginning.as_ref().and_then(begins_at);
    let begins_at = begins_at.as_ref();
    let is_pushed = record.progress.run.pipeline().has_work();
    if is_pushed && let Some(name) = &record.branch {
        let from = begins_at.map(StartCommit::commit);
        if let Some(ended) =
            kept_from_push(trees, settings, name.branch(), from, refused, ctx).await
        {
            return Ok(ended);
        }
    }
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
        if let Some(lease) = &record.lease
            && let Err(failure) = lease.clear_for_a_run_without_copies(trees)
        {
            tell(&failure);
            return Ok(broken(
                "files that another run copied into its tree could not be removed".to_owned(),
            ));
        }
        let planned = |start: &TreeStart<'_>| match &record.lease {
            Some(lease) => trees.use_prepared(&lease.path, start),
            None => trees.reserve(run.key(), start),
        };
        let start = |name: &BranchName| {
            let beginning = beginning.as_ref();
            let branch = start_on(beginning, begins_at, has_chosen_name, name);
            planned(&TreeStart {
                base: &settings.base,
                branch,
                is_pushed,
            })
        };
        let name = match (&then, &record.branch) {
            (Some(then), _) => Ok(then.branch.clone()),
            (None, Some(chosen)) => Ok(chosen.branch().clone()),
            (None, None) => branch_for(
                &connection.me.member.handle,
                settings.branch_prefix.as_ref(),
                &run.item().to_string(),
                "work",
            )
            .map_err(TreeError::from),
        };
        let brought = match beginning.as_ref().and_then(Beginning::pull) {
            Some(pull) => trees.bring_commit(&settings.base, &pull.reference(), &pull.asked.head),
            None => Ok(()),
        };
        let made = brought.and(name).and_then(|name| start(&name));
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
        let beginning = beginning.as_ref();
        let start = TreeStart {
            base: &settings.base,
            branch: start_on(beginning, begins_at, has_chosen_name, &place.branch),
            is_pushed,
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
    // Until here the branch was only planned, and another run could get its name meanwhile.
    record.named_at = Some(OffsetDateTime::now_utc());
    checkpoint(journal, record)?;
    if is_pushed && !has_chosen_name {
        let from = place.from.as_ref().map(StartCommit::commit);
        if let Some(ended) =
            kept_from_push(trees, settings, &place.branch, from, refused, ctx).await
        {
            return Ok(ended);
        }
    }
    if let Some(then) = &then {
        let had = have_in_pull(connection, journal, record, then, &place).await;
        return Ok(match had {
            Ok(()) => Step::AssignedIn {
                place: Box::new(place),
                pull: then.asked.pr.clone(),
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

/// The end of a run that may not push `branch`, which is to begin `from` a commit when that is not its base;
/// none when it may. The push of a run runs no hook among its tree's files, so yw's own check of the push is
/// made before anything is claimed. Whoever is to know why is told by `refused`.
async fn kept_from_push(
    trees: &Trees,
    settings: &RunSettings,
    branch: &BranchName,
    from: Option<&CommitSha>,
    refused: impl Fn(&Failure),
    ctx: &Context,
) -> Option<Step> {
    let push = format!(
        "refs/heads/{branch} {0} refs/heads/{branch} {0}\n",
        from.map_or_else(|| "0".repeat(40), ToString::to_string)
    );
    let remote = match trees.remote_of(&settings.base) {
        Ok(remote) => remote,
        Err(error) => {
            tracing::debug!(%error, "the push remote could not be found");
            return Some(broken("its remote could not be found".to_owned()));
        }
    };
    let to = PushedTo {
        remote: Some(&remote),
        url: None,
    };
    let refusal = check_push(&push, to, ctx).await.err()?;
    refused(&refusal);
    tracing::debug!(code = refusal.code, "the branch cannot be pushed");
    Some(broken("its branch cannot be pushed".to_owned()))
}

/// The commit that a run of this `beginning` begins from, when that is not its base.
fn begins_at(beginning: &Beginning) -> Option<StartCommit> {
    match beginning {
        Beginning::Pull(then) => Some(StartCommit::Shown(then.asked.head.clone())),
        Beginning::Run(then) => then.from.clone(),
    }
}

/// The branch `name` for a run of this `beginning`, which is new unless the run goes on in that of a pull
/// request, `from` a commit when that is not its base. A name that its person chose is had as it is or not at
/// all.
fn start_on<'a>(
    beginning: Option<&'a Beginning>,
    from: Option<&'a StartCommit>,
    is_chosen: bool,
    name: &'a BranchName,
) -> StartBranch<'a> {
    match beginning.and_then(Beginning::goes_on_in) {
        Some(then) => then.start(),
        None if is_chosen => StartBranch::Exact { name, from },
        None => StartBranch::Free { name, from },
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
        | TreeError::NotDeleted { .. }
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
        | TreeError::RemoteStopped
        | TreeError::Elsewhere => return None,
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
