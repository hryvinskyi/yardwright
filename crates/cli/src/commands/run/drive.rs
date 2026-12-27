//! The work of a run from the state it is in to the one it waits or ends in.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use yw_run::{ItemBrief, Spent, State, Step};
use yw_run_local::{
    Agents, Checker, Environment, GhForge, Programs, Publisher, Rounds, RunSettings, Stage,
    StageEvent, StageResult, Trees, WorktreeMode,
};

use super::super::agents::{programs, run_variable};
use super::super::item_files;
use super::super::journal::Journal;
use super::super::journal::record::{
    Destination, PendingCode, PendingNotice, PublicationPending, Record,
};
use super::super::lease::UNHEARD_LIMIT;
use super::super::order::{Refusal, places};
use super::super::words::SaidOnServer;
use super::destination::{changed_destination, checked_work_forge};
use super::policy::{
    check_selected_isolations, is_base_chosen, pin_policy, policy, verify_active_policy,
};
use super::prepare::prepare;
use super::questions::{said_beside, what_is_asked};
use super::telling::{describe, line, stands_elsewhere};
use super::tree::{confirm_slot, keep_worktree, owned_tree, pooled, release_tree, take_slot};
use super::{
    Caller, GH, account, begin_stage, broken, checkpoint, ci, claims, handoff, is_reviewed,
    limit_reached, publication, runs_root, settle, stepped, taken_up, tell, unwritable,
};
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// Does the locked run's work from its state on and tells the server how it ended. Work that the
/// forge's checks send back is done as any other round, on the same pull request.
pub(super) async fn drive(
    connection: &Connection,
    journal: &Journal,
    mut record: Record,
    settings: &RunSettings,
    mut programs: Option<Programs<'_>>,
    ctx: &Context,
    caller: &Caller<'_>,
) -> Result<(), Failure> {
    // One signal for every round: a stop between two of them ends the run too.
    loop {
        let work = programs.take();
        let driven = drive_once(connection, journal, record, settings, work, caller, ctx).await?;
        let Driven::SentBack(sent_back) = driven else {
            return Ok(());
        };
        record = *sent_back;
        let selected = self::programs(settings, is_reviewed(&record), ctx)?;
        pin_policy(journal, &mut record, settings, Some(&selected))?;
        programs = Some(selected);
    }
}

enum Driven {
    /// The run ended or waits for a person.
    Over,
    /// The forge's checks refused the published commit and the agent has rounds left to fix it.
    SentBack(Box<Record>),
}

async fn drive_once(
    connection: &Connection,
    journal: &Journal,
    mut record: Record,
    settings: &RunSettings,
    programs: Option<Programs<'_>>,
    caller: &Caller<'_>,
    ctx: &Context,
) -> Result<Driven, Failure> {
    let stop = &caller.stop;
    let key = record.progress.run.key().clone();
    record.interrupt_stage();
    record.progress.run.go_on();
    if record.publication.is_none()
        && let Some(limit) = record.progress.run.limit_before_work()
    {
        record.progress.run = settle(&record.progress.run, limit_reached(limit));
        record.told = false;
        checkpoint(journal, &record)?;
    }
    let remaining = Duration::try_from(
        record
            .progress
            .run
            .limits()
            .time_left(record.progress.run.spent()),
    )
    .unwrap_or_default();
    let started_work = Instant::now();
    // Give reconciliation time to observe an earlier write. An exhausted
    // run stops at the publication guard before initiating any new one.
    let budget = if record.publication.as_ref().is_some_and(|attempt| {
        remaining.is_zero()
            || matches!(
                attempt.phase,
                yw_run::PublicationPhase::Create | yw_run::PublicationPhase::Found { .. }
            )
    }) {
        remaining.max(Duration::from_secs(120))
    } else {
        remaining
    };
    let deadline = started_work
        .checked_add(budget)
        .ok_or_else(|| Failure::config("invalid_run_time", "The run time is too large."))?;
    let trees = Trees::new(&record.checkout, &runs_root(&record.checkout))
        .with_budget(deadline, Arc::clone(stop));
    let working_forge = if programs.is_some() && record.progress.run.state().is_working() {
        Some(checked_work_forge(&trees, settings, &record)?.with_budget(deadline, Arc::clone(stop)))
    } else {
        None
    };
    if settings.worktree == WorktreeMode::Pool
        && *record.progress.run.state() == State::Preparing
        && record.progress.run.workplace().is_none()
        && record.lease.is_none()
        && programs.is_some()
    {
        take_slot(connection, ctx, journal, &mut record, deadline).await?;
    }
    let words = SaidOnServer::to(connection, &key);
    let watch = match &record.lease {
        Some(lease) if record.progress.run.state().is_working() => {
            confirm_slot(connection, ctx, &record).await?;
            Some(lease.watch(connection, ctx, Arc::clone(stop), journal, UNHEARD_LIMIT)?)
        }
        // The forge's checks can be waited for without the tree.
        Some(lease) if ci::due(&record) && lease.confirm_if_present(connection, ctx).await? => {
            Some(lease.watch(connection, ctx, Arc::clone(stop), journal, UNHEARD_LIMIT)?)
        }
        _ => None,
    };
    if let (Some(programs), Some(forge)) = (programs, working_forge) {
        check_selected_isolations(&programs)?;
        let (implementer, reviewer) = (programs.implementer, programs.reviewer);
        if *record.progress.run.state() == State::Preparing
            && record.progress.run.workplace().is_none()
        {
            let (stage, started) = begin_stage(journal, &mut record, Stage::Workspace)?;
            let order = caller.order;
            let brought = item_files::bring(connection, journal, &mut record, stop).await;
            let step = if stop.load(Ordering::Relaxed) {
                Step::Stopped
            } else if let Err(failure) = brought {
                if let Some(order) = order {
                    order.because(Refusal::of(&failure, &places(ctx)));
                }
                broken(format!(
                    "the item's files could not be copied for its agents ({})",
                    failure.code
                ))
            } else {
                prepare(
                    connection,
                    &trees,
                    journal,
                    &mut record,
                    settings,
                    order,
                    ctx,
                )
                .await?
            };
            record.stage(StageEvent::Finished(
                stage.finished(started.elapsed(), StageResult::step(&step)),
            ));
            let elapsed =
                time::Duration::try_from(started_work.elapsed()).unwrap_or(time::Duration::MAX);
            record.progress.run = stepped(&record.progress.run, step, Spent::time(elapsed));
            if record.progress.run.workplace().is_some() {
                record.preparing_tree = None;
            }
            checkpoint(journal, &record)?;
        }
        if let Some(place) = record.progress.run.workplace() {
            owned_tree(&record, &place.tree, ctx)?;
        }
        if record.progress.run.goes_on() {
            // It holds its item. What it does from here, long as it takes, its reports tell.
            caller.begun();
        }
        if record.progress.run.state().is_working() && record.primary.is_none() {
            let detail = connection
                .client
                .item(record.item())
                .await
                .map_err(|error| connection.failed(error))?;
            if let Some(claim) = detail
                .claim
                .clone()
                .filter(|claim| claim.holder == connection.me.member.handle)
            {
                record.primary = Some(claims::linked(detail, claim));
                checkpoint(journal, &record)?;
            }
        }
        // Commits name the issues, and a pipeline without work makes none.
        let named = if record.progress.run.pipeline().has_work() {
            account::issues_for_run(&record, settings, &forge)
        } else {
            Ok(Vec::new())
        };
        let issues = match named {
            Ok(issues) => issues,
            Err(error) if record.progress.run.state().is_working() => {
                tracing::debug!(
                    code = error.code,
                    "the run's issue references could not be verified"
                );
                let step = if stop.load(Ordering::Relaxed) {
                    Step::Stopped
                } else {
                    broken("the run's issue references could not be verified".to_owned())
                };
                record.progress.run = settle(&record.progress.run, step);
                checkpoint(journal, &record)?;
                Vec::new()
            }
            Err(_) => Vec::new(),
        };
        let locations = ctx.locations().ok();
        let own = |name: &str| run_variable(ctx, locations.as_ref(), name);
        let agents = Agents::new(
            Environment::new(&own, &settings.variables),
            Agents::GRACE,
            Arc::clone(stop),
        )
        .with_isolations(&programs.isolations)
        .telling(&**journal.steps());
        let checker = Checker::new(
            Environment::new(&own, &settings.variables),
            Agents::GRACE,
            Arc::clone(stop),
        );
        let checkout = record.checkout.clone();
        let pinned = policy(settings, &programs, is_base_chosen(&record));
        let reviewed = is_reviewed(&record);
        let policy_check = || verify_active_policy(&checkout, &pinned, reviewed, ctx);
        let publisher = Publisher::new(&trees, &forge).with_policy_check(&policy_check);
        let records = journal.records();
        let kept = record.kept.as_ref().filter(|kept| kept.stays_off());
        let shown = publication::replaced(&record);
        let began_at = kept.map(|kept| kept.head.clone()).or_else(|| shown.clone());
        let home = std::env::home_dir().unwrap_or_default();
        let rounds = Rounds {
            agents: &agents,
            checker: &checker,
            trees: &trees,
            publisher: &publisher,
            implementer,
            reviewer,
            settings,
            records: &records,
            stop,
            words: &words,
            began_at: began_at.as_ref(),
            shown: shown.as_ref(),
            home: &home,
        };
        let files = if record.progress.run.goes_on() {
            item_files::bring(connection, journal, &mut record, stop).await?;
            // Asked to stop meanwhile, it does no work, and may lack some of them.
            if stop.load(Ordering::Relaxed) {
                None
            } else {
                item_files::at_hand(journal, &record)?
            }
        } else {
            None
        };
        let (title, text) = (record.title.clone(), record.text.clone());
        let item = ItemBrief {
            id: record.item(),
            title: &title,
            text: &text,
            files: files.as_ref(),
        };
        // The rounds wait on processes for as long as the run's time; nothing else runs meanwhile.
        while record.progress.run.goes_on() {
            let progress = record.progress.clone();
            record.progress = rounds
                .work_for_publication(
                    &item,
                    progress,
                    settings.referred(&issues),
                    &mut |progress, stage| {
                        let is_elsewhere = stands_elsewhere(&record.progress.run, &progress.run);
                        record.progress = progress.clone();
                        if let Some(stage) = stage {
                            record.stage(stage);
                        }
                        journal.write(&record)?;
                        if is_elsewhere {
                            journal.note(&describe(&record));
                        }
                        Ok(())
                    },
                )
                .map_err(|error| unwritable(&key, &error))?;
            if *record.progress.run.state() != State::Publishing {
                break;
            }
            confirm_slot(connection, ctx, &record).await?;
            publication::intent(connection, journal, &mut record, &rounds, &forge, &issues).await?;
            if record.publication.is_some() || *record.progress.run.state() == State::Publishing {
                break;
            }
        }
    }
    if *record.progress.run.state() == State::Publishing
        && let Some(attempt) = &record.publication
    {
        let target = &attempt.target;
        if let Some(saved) = &record.destination {
            if !saved.matches(&target.repository, target.base.as_str()) {
                return Err(changed_destination(&key));
            }
        } else {
            // The old attempt identifies where publication began, even if a rebase clears it.
            record.destination = Some(Destination::new(&target.repository, target.base.as_str()));
            checkpoint(journal, &record)?;
        }
        confirm_slot(connection, ctx, &record).await?;
        caller.begun();
        let forge = GhForge::for_base(Path::new(GH), &trees, &settings.base)
            .map_err(publication::forge_failure)?
            .with_budget(deadline, Arc::clone(stop));
        let checkout = record.checkout.clone();
        let pinned = record.policy.clone();
        let reviewed = is_reviewed(&record);
        let policy_check = || {
            let pinned = pinned
                .as_ref()
                .ok_or_else(|| "the recorded publication policy is missing".to_owned())?;
            verify_active_policy(&checkout, pinned, reviewed, ctx)
        };
        let publisher = Publisher::new(&trees, &forge).with_policy_check(&policy_check);
        let locations = ctx.locations().ok();
        let own = |name: &str| run_variable(ctx, locations.as_ref(), name);
        let checker = Checker::new(
            Environment::new(&own, &settings.variables),
            Agents::GRACE,
            Arc::clone(stop),
        );
        publication::advance(
            connection,
            journal,
            &mut record,
            &publication::Advance {
                trees: &trees,
                forge: &forge,
                publisher: &publisher,
                settings,
                checker: &checker,
                stop,
            },
        )
        .await?;
    }
    let left = taken_up::leave_standing(connection, &trees, journal, &mut record, ctx).await?;
    if record.publication.is_some() {
        let forge =
            GhForge::new(Path::new(GH), &record.checkout).with_budget(deadline, Arc::clone(stop));
        if stop.load(Ordering::Relaxed) || Instant::now() >= deadline {
            if record.pending.is_none()
                && (!handoff::handoffs_complete(&record) || handoff::label_pending(&record))
            {
                record.pending = Some(PublicationPending::Notice(PendingNotice::new(
                    PendingCode::HandoffInterrupted,
                )));
                checkpoint(journal, &record)?;
            }
        } else {
            handoff::handoff(connection, journal, &mut record, &forge).await?;
        }
        if handoff::handoffs_complete(&record) {
            if !left
                && ci::due(&record)
                && let Some(waiting) = &settings.ci
            {
                let whole = Duration::try_from(waiting.longest_wait()).unwrap_or_default()
                    + Duration::from_secs(600);
                let until = Instant::now().checked_add(whole).ok_or_else(|| {
                    Failure::config("invalid_run_time", "The CI wait is too large.")
                })?;
                let forge = GhForge::new(Path::new(GH), &record.checkout)
                    .with_budget(until, Arc::clone(stop));
                let trees = Trees::new(&record.checkout, &runs_root(&record.checkout))
                    .with_budget(until, Arc::clone(stop));
                let follower = ci::Watch {
                    forge: &forge,
                    trees: &trees,
                    base: &settings.base,
                    settings: waiting,
                    stop,
                    // A tree that is being given up is on the run's branch no more.
                    fixable: !keep_worktree(&record.progress.run)
                        && !record.cleanup_pending
                        && if pooled(&record) {
                            watch.is_some()
                        } else {
                            let place = record.progress.run.workplace();
                            place.is_some_and(|place| place.tree.exists())
                        },
                    words: &words,
                };
                caller.begun();
                ci::follow(connection, journal, &mut record, &follower).await?;
                if record.progress.run.state().is_working() {
                    return Ok(Driven::SentBack(Box::new(record)));
                }
            }
            drop(watch);
            release_tree(connection, &trees, journal, &mut record, ctx).await?;
        }
    } else if !record.told || record.cleanup_pending {
        drop(watch);
        tell(connection, &trees, journal, &mut record, ctx).await?;
        checkpoint(journal, &record)?;
        if *record.progress.run.state() == State::Answered {
            // To hand its item over is all that a run which answered can go on with.
            caller.begun();
        }
    }
    item_files::clear(journal, &record);
    println!("{}", line(&record));
    let more = if *record.progress.run.state() == State::Answered {
        said_beside(&record)
    } else {
        what_is_asked(&record)
    };
    print!("{}", more.unwrap_or_default());
    if record.progress.run.held_up().is_some() {
        println!("Settle what held it up, then go on by yw run resume {key}.");
    }
    Ok(Driven::Over)
}
