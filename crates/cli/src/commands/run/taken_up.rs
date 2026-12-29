//! Work a person asks for on a pull request that waits for them: the run whose it is brings its branch
//! back into a tree, brings in what its base got meanwhile where they ask for that, has its agent do
//! what they said on the same pull request, and gives it back to them.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_run::sessions::PutOff;
use yw_run::{Bringing, State, Step, TakenUp};
use yw_run_local::{CheckedPrStatus, GhForge, Progress, Standing, Trees};

use super::super::agents::programs;
use super::super::journal::Journal;
use super::super::journal::record::{KeptWork, Record};
use super::super::takeover::{LeftWaiting, Takeovers};
use super::super::wording::spent;
use super::super::words::{let_go, look, take};
use super::claims::verify_claims;
use super::crew::{Crew, Team};
use super::destination::GH;
use super::layout::{checkout_of, run_trees, runs_root};
use super::policy::{is_reviewed, pin_policy, saved_settings};
use super::questions::{lift_question, said_beside};
use super::rescue::rescue_work;
use super::resume::Aim;
use super::reviewed::reconcile_review;
use super::saved::checkpoint;
use super::stepping::settle;
use super::tree::{missing_lease, pooled, release_tree, standalone_tree, take_slot};
use super::{ci, publication};
use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};

/// The time that finding the pull request and bringing its branch back may take. A tree that is let
/// go of in between, and what cleans up after it, takes none of it.
const TIME: Duration = Duration::from_secs(600);

/// Gives the run what its person said since its pull request became theirs, and what it had written
/// down before its work was cut short, and brings in what its base got meanwhile where the `aim` is
/// that: `record` is at work in a tree again, with the team this returns. None
/// when there is nothing to do, when the pull request was merged or closed, and when the run is stopped
/// meanwhile.
///
/// # Errors
/// A [`Failure`] when the server does not say whether anything was said, when a picture that goes with
/// it cannot be copied here, or when the run cannot work on:
/// a limit is spent, what it is told asks for agents or a session it cannot have here, its settings or its
/// claim changed, its agent lacks a variable, somebody else pushed
/// to its branch, or its branch cannot be brought back. What was said waits on.
pub(super) async fn take_up(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    aim: Aim,
    stop: &Arc<AtomicBool>,
    ctx: &Context,
) -> Result<Option<Team>, Failure> {
    let Some((target, pull)) = ci::published(record)
        .filter(|_| matches!(record.progress.run.state(), State::WaitingForPerson(_)))
    else {
        return Ok(None);
    };
    let key = record.progress.run.key().clone();
    // What waits is taken with any work there is, so it is looked at whatever the aim.
    let waits = look(connection, journal, &record.progress.run, stop).await?;
    if waits.is_none() {
        leave(journal, record, None)?;
    }
    let has_more = aim == Aim::BringInBase || !record.progress.run.told().is_empty();
    if !(has_more || waits.is_some()) || stop.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let deadline = Instant::now() + TIME;
    let forge =
        GhForge::new(Path::new(GH), &record.checkout).with_budget(deadline, Arc::clone(stop));
    let observed = forge
        .checked_pull(&target, &pull)
        .map_err(publication::forge_failure)?;
    if observed.status != CheckedPrStatus::Open {
        reconcile_review(connection, journal, record, &pull).await?;
        return Ok(None);
    }
    if let Some(limit) = record.progress.run.limit_before_agent() {
        return Err(Failure::refused(
            "run_limit_spent",
            format!(
                "Run {key} cannot {}: {}. Start a new run for it.",
                match aim {
                    Aim::GoOn => "work on what you said",
                    Aim::BringInBase => "bring its base in",
                },
                spent(limit)
            ),
        ));
    }
    let settings = saved_settings(record, &checkout_of(record)?)?;
    let programs = programs(&settings, is_reviewed(record), ctx)?;
    pin_policy(journal, record, &settings, Some(&programs))?;
    let crew = Crew::now(programs, record, &settings, ctx)?;
    let team = Team::new(settings, Some(crew));
    let settings = &team.settings;
    let takeovers = Takeovers::of(record, &team.proofs, ctx);
    let waits = match waits {
        Some(said) => match takeovers.takes(&said, record.progress.sessions.as_ref()) {
            Ok(()) => Some(said),
            Err(_) if has_more => None,
            Err(left) => {
                leave(journal, record, Some(&left.put_off))?;
                return Err(left.into_failure(&key));
            }
        },
        None => None,
    };
    verify_claims(connection, record).await?;

    let trees = run_trees(record).with_budget(deadline, Arc::clone(stop));
    let is_the_runs = observed.head == target.head
        || match forge
            .base_merged_by(&target, &observed.head)
            .map_err(publication::forge_failure)?
        {
            Some(base) => trees
                .is_plain_merge(&settings.base, &target, &observed.head, &base)
                .map_err(not_brought_back)?,
            None => false,
        };
    if !is_the_runs {
        return Err(Failure::refused(
            "run_branch_moved",
            format!(
                "Somebody else pushed to the branch of run {key}, so its agent does not work on it any more. Go on there by hand, or start a new run."
            ),
        ));
    }
    let left = record
        .kept
        .clone()
        .filter(|kept| stands_at(&record.checkout, &target.branch).as_ref() == Some(&kept.head));
    let is_beside = left.as_ref().is_some_and(|kept| kept.on != observed.head);
    let (trees, deadline) = if record.cleanup_pending {
        release_tree(connection, &trees, journal, record, ctx).await?;
        let deadline = Instant::now() + TIME;
        (trees.with_budget(deadline, Arc::clone(stop)), deadline)
    } else {
        (trees, deadline)
    };
    if pooled(record) && record.lease.is_none() {
        take_slot(connection, ctx, journal, record, deadline).await?;
    }
    let standing = Standing {
        base: &settings.base,
        target: &target,
        head: &observed.head,
        kept: left.as_ref().map(|kept| &kept.head),
    };
    let brought = bring_back(connection, &trees, record, &standing, ctx).await;
    // They may have taken it back, said something else or stopped the run while the tree was made.
    let taken = match brought {
        Ok(_) if stop.load(Ordering::Relaxed) => Ok((None, None)),
        Ok(place) => match coming(&trees, &standing, is_beside, aim) {
            Ok(brings) => {
                if aim == Aim::BringInBase && !has_base(brings.as_ref()) {
                    println!("The branch of run {key} holds its base as it is now.");
                }
                let up = TakenUp {
                    place,
                    said: waits,
                    brings,
                };
                work_for(connection, journal, &record.progress, up, stop, &takeovers).await
            }
            Err(error) => Err(not_brought_back(error)),
        },
        Err(failure) => Err(failure),
    };
    let (up, left) = match taken {
        Ok((Some(taken), left)) => (taken, left),
        not_taken => {
            if let Err(kept) = release_tree(connection, &trees, journal, record, ctx).await {
                tracing::debug!(code = kept.code, "the tree of a run not taken up is kept");
            }
            return match not_taken? {
                (_, Some(left)) => {
                    leave(journal, record, Some(&left.put_off))?;
                    Err(left.into_failure(&key))
                }
                (_, None) => Ok(None),
            };
        }
    };
    let sending = up.said.as_ref().map(|said| said.key.clone());
    let begins_at = stands_at(&record.checkout, &up.place.branch);
    // A base that comes in for its person to have on the pull request takes all the branch holds along.
    record.kept = record
        .kept
        .take()
        .filter(|kept| Some(&kept.head) == begins_at.as_ref())
        .map(|kept| KeptWork {
            goes_along: has_base(up.brings.as_ref()),
            ..kept
        });
    record.shown = Some(observed.head).filter(|head| *head != target.head);
    record.standing = record.publication.take();
    record.told = false;
    record.progress.run = settle(&record.progress.run, Step::TakenUp(Box::new(up)));
    record.progress.puts_off(left.map(|left| left.put_off));
    checkpoint(journal, record)?;
    if let Some(sending) = sending {
        let_go(connection, &key, &sending).await;
    }
    journal.note("taken_up");
    Ok(Some(team))
}

/// Writes down which words of its person the run leaves waiting, when that is news.
fn leave(journal: &Journal, record: &mut Record, put_off: Option<&PutOff>) -> Result<(), Failure> {
    let sessions = record.progress.sessions.as_ref();
    if sessions.is_none_or(|sessions| sessions.put_off() == put_off) {
        return Ok(());
    }
    record.progress.puts_off(put_off.cloned());
    checkpoint(journal, record)
}

/// Whether what comes into the branch is, at the last, what the base got and the pull request does not
/// show.
fn has_base(brings: Option<&Bringing>) -> bool {
    brings.is_some_and(Bringing::leads_to_the_base)
}

/// What the pull request shows, when the commits the run left here are `is_beside` that, and then the
/// base as it is now, when that is the `aim` and the pull request does not hold it. Commits of the run
/// that hold it already show it to nobody.
fn coming(
    trees: &Trees,
    standing: &Standing<'_>,
    is_beside: bool,
    aim: Aim,
) -> Result<Option<Bringing>, yw_run_local::TreeError> {
    let holds = trees.base_in(standing.head, standing.base)?;
    let base = match aim {
        Aim::GoOn => None,
        Aim::BringInBase => {
            Some(trees.base_now(standing.base)?).filter(|base_now| *base_now != holds)
        }
    }
    .map(Bringing::of_base);
    Ok(if is_beside {
        Some(Bringing {
            commit: standing.head.clone(),
            base: holds,
            conflicts: Vec::new(),
            then: base.map(Box::new),
        })
    } else {
        base
    })
}

/// `up`, whose words are those its person was seen to have said, with what they say now in their
/// place; none when there is nothing to do. Beside it, the words that wait on as this machine cannot do what
/// they ask for.
async fn work_for(
    connection: &Connection,
    journal: &Journal,
    progress: &Progress,
    up: TakenUp,
    stop: &AtomicBool,
    takeovers: &Takeovers<'_>,
) -> Result<(Option<TakenUp>, Option<LeftWaiting>), Failure> {
    let taking = take(connection, journal, progress, up.said, stop, takeovers).await?;
    // Stopped, it may lack a picture of what was said, which waits on.
    if stop.load(Ordering::Relaxed) {
        return Ok((None, None));
    }
    let (said, left) = match taking {
        Ok(said) => (said, None),
        Err(left) => (None, Some(left)),
    };
    let is_work = said.is_some() || !progress.run.told().is_empty() || has_base(up.brings.as_ref());
    Ok((is_work.then_some(TakenUp { said, ..up }), left))
}

/// Gives the pull request back to its person as it was last published when work on it ended there.
/// Whether that work was cut short: what there is of it is kept on the run's local branch. An agent
/// that was only asked something adds nothing to what was kept there before. What the agent said is
/// printed, of work that was cut short only when it `was_heard` in this stretch: its last words may be
/// of an earlier one.
pub(super) async fn leave_standing(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
    was_heard: bool,
    ctx: &Context,
) -> Result<bool, Failure> {
    if !ended_on_standing(record) {
        return Ok(false);
    }
    let cut_short = record.progress.run.unfinished().is_some();
    if cut_short {
        rescue_work(connection, trees, journal, record, ctx).await?;
    }
    // Work that was not owed may have been brought together with what the pull request got.
    record.kept = kept(record, trees);
    if let Some(said) = said_beside(record).filter(|_| was_heard || !cut_short) {
        print!("{said}");
    }
    if !cut_short && record.kept.is_some() {
        println!("The work it left before is on its branch and not in the pull request yet.");
    }
    lift_question(connection, journal, record, "ended").await?;
    record.publication = record.standing.take();
    record.shown = None;
    record.pending = None;
    checkpoint(journal, record)?;
    Ok(cut_short)
}

/// What the run's branch holds on this machine and its pull request does not show, when only the run
/// has worked on it.
fn kept(record: &Record, trees: &Trees) -> Option<KeptWork> {
    let run = &record.progress.run;
    let place = run.workplace().filter(|_| !run.tree_changed())?;
    let head = stands_at(&record.checkout, &place.branch)?;
    let on = publication::replaced(record)?;
    // Work that is not owed stays so while nothing is added to it, whatever was said of it. That it was
    // brought together with what the pull request shows adds nothing.
    let is_still = |kept: &KeptWork| {
        kept.head == head
            || trees.joins(&head, &kept.head, &on).unwrap_or_else(|error| {
                tracing::debug!(%error, "what the run's branch joins could not be read");
                false
            })
    };
    let before = record.kept.as_ref().filter(|kept| is_still(kept));
    let owed = !run.told().is_empty() && before.is_none_or(|kept| kept.owed);
    (head != on).then_some(KeptWork {
        head,
        on,
        owed,
        goes_along: false,
    })
}

/// Where the run's branch stands on this machine, when git says.
fn stands_at(checkout: &Path, branch: &BranchName) -> Option<CommitSha> {
    yw_run_local::branch_at(checkout, branch).unwrap_or_else(|error| {
        tracing::debug!(%error, "where the run's branch stands could not be read");
        None
    })
}

/// Checks the run's branch out again, in its slot of the pool or in the tree that was its own.
async fn bring_back(
    connection: &Connection,
    trees: &Trees,
    record: &Record,
    standing: &Standing<'_>,
    ctx: &Context,
) -> Result<yw_run::Workplace, Failure> {
    let tree = if pooled(record) {
        let lease = record.lease.as_ref().ok_or_else(missing_lease)?;
        lease.confirm(connection, ctx).await?;
        lease.check_local(&record.checkout, ctx)?;
        lease.path.clone()
    } else {
        let own = runs_root(&record.checkout).join(record.progress.run.key().as_str());
        standalone_tree(record, &own)?;
        own
    };
    trees
        .bring_back(&tree, pooled(record), standing)
        .map_err(not_brought_back)
}

pub(super) fn not_brought_back(error: yw_run_local::TreeError) -> Failure {
    let said = |why: &str| {
        sentence(&format!(
            "the run's branch could not be checked out again: {why}"
        ))
    };
    Failure::refused("run_branch_not_brought_back", said(&error.to_string()))
        .telling(said(&error.diagnostic()))
}

/// Whether work on the run's open pull request ended before it was published.
pub(super) fn ended_on_standing(record: &Record) -> bool {
    record.standing.is_some()
        && record.publication.is_none()
        && matches!(record.progress.run.state(), State::WaitingForPerson(_))
}
