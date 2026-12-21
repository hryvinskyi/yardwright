//! Starting, resuming and following runs.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rand::RngExt as _;
use serde::Serialize;

use yw_client::api::{
    ClaimOutcome, ClaimRequest, Claimed, HoldRecorded, HoldRequest, HoldUntil, Issue, ItemContext,
    OwnedClaim, ReasonRequest, ReviewRequest, RunNoteKind,
};
use yw_client::credentials::CredentialKey;
use yw_client::git_dirs::GitDirs;
use yw_client::paths::same_dir;
use yw_client::private_file::Principal;
use yw_client::state::StateDir;
use yw_client::worktree_pool::{marker_file, read_settings};
use yw_domain::ids::HoldId;
use yw_domain::item::{HoldKind, ItemKey, NoteText};
use yw_domain::radar::BranchName;
use yw_run::{
    Failure as RunFailure, ItemBrief, Limit, Questions, Run, RunKey, Spent, State, Step,
    commit_message,
};
use yw_run_local::{
    Agents, CheckedPrStatus, Checker, Environment, GhForge, Programs, Progress, Publisher, Rounds,
    RunSettings, Stage, StageEvent, StageMetric, StageResult, Trees, branch_for,
};

use super::diagnostics::{require_standalone, select, settings};
use super::journal::{
    Driving, Journal, LinkedClaim, PendingCode, PendingNotice, Policy, PublicationPending, Record,
};
use crate::commands::check::push::{PushedTo, check_push};
use crate::commands::work::branch::{self, NamedBranch};
use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};

/// The program a run reaches GitHub through, as the person signed in to it.
const GH: &str = "gh";

#[path = "publication.rs"]
mod publication;

/// Starts a run of the item `key`, its claim declaring the item's areas and `areas`.
///
/// # Errors
/// A [`Failure`] when the run cannot start; one that started ends in its journal instead.
pub async fn start(
    key: &ItemKey,
    areas: Vec<String>,
    related: Vec<ItemKey>,
    ctx: &Context,
) -> Result<(), Failure> {
    let dirs = GitDirs::around(&ctx.cwd).ok_or_else(|| {
        Failure::config(
            "no_checkout",
            "Run yw run in a checkout of the repository the item is about.",
        )
    })?;
    let checkout = dirs
        .main_work_tree()
        .unwrap_or_else(|| dirs.work_tree().to_path_buf());
    let settings = settings(&dirs)?;
    require_standalone(&settings)?;
    let programs = programs(&settings, ctx)?;
    let connection = ctx.connect().await?;
    let item = connection.resolve(key).await?;
    let detail = connection
        .client
        .item(item)
        .await
        .map_err(|error| connection.failed(error))?;
    let mut seen = BTreeSet::from([item]);
    let mut linked = Vec::new();
    let live = if related.is_empty() {
        Vec::new()
    } else {
        connection
            .client
            .status()
            .await
            .map_err(|error| connection.failed(error))?
            .live
    };
    for key in related {
        let item = connection.resolve(&key).await?;
        if !seen.insert(item) {
            continue;
        }
        let held = live
            .iter()
            .find(|held| held.item.id == item && held.claim.holder == connection.me.member.handle)
            .ok_or_else(|| {
                Failure::refused(
                    "related_claim_required",
                    format!("Claim related work item #{item} before adding it to a run."),
                )
            })?;
        linked.push(LinkedClaim {
            item,
            issue: held.item.external_ref.clone(),
            claimed_at: held.claim.claimed_at,
        });
    }
    let declared: BTreeSet<String> = detail
        .item
        .areas_hint
        .iter()
        .map(ToString::to_string)
        .chain(areas)
        .collect();
    let key = RunKey::parse(&format!(
        "r-{:012x}",
        rand::rng().random::<u64>() & 0xffff_ffff_ffff
    ))
    .map_err(|error| Failure::config("no_run_key", sentence(&error.to_string())))?;
    let record = Record {
        title: detail.item.title.to_string(),
        text: detail
            .context
            .as_ref()
            .map(|context| context.summary.clone())
            .unwrap_or_default(),
        checkout,
        areas: declared.into_iter().collect(),
        progress: Progress {
            run: Run::new(key.clone(), item, settings.limits),
            session: None,
            summary: String::new(),
            assumptions: Vec::new(),
        },
        preparing_tree: None,
        policy: Some(policy(&settings, &programs)),
        told: false,
        hold: None,
        related: linked,
        primary: None,
        claim_session: None,
        primary_ownership: None,
        publication: None,
        acknowledged: BTreeSet::new(),
        settled: BTreeSet::new(),
        labeled: false,
        pending: None,
        status_read_failure: None,
        stages: Vec::new(),
        safe_diagnostics: true,
        cleanup_pending: false,
    };
    let journal = Journal::of(connection.state.runs(), &key, principal(ctx));
    let _driving = lock_run(&journal, &key)?;
    journal
        .write(&record)
        .map_err(|error| unwritable(&key, &error))?;
    journal.note(&format!("started for #{item}"));
    println!("Run {key} of #{item} started; yw run log {key} shows what it does.");
    drive(
        &connection,
        &journal,
        record,
        &settings,
        Some(programs),
        ctx,
    )
    .await
}

/// Goes on with the run `key` where it stopped.
///
/// # Errors
/// A [`Failure`] when there is no such run, or it cannot go on.
pub async fn resume(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    check_recorded_worktree(key, ctx)?;
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let _driving = lock_run(&journal, key)?;
    let mut record = read(&journal, key)?;
    require_recorded_worktree(&record)?;
    if record.publication.is_some() {
        let tree_remains = record
            .progress
            .run
            .workplace()
            .is_some_and(|place| place.tree.exists());
        if !record.cleanup_pending
            && !tree_remains
            && !publication::label_pending(&record)
            && (matches!(
                record.progress.run.state(),
                State::Merged(_) | State::Rejected(_)
            ) || publication::handoffs_complete(&record))
        {
            println!(
                "Run {key} is {}: there is nothing to go on with.",
                record.progress.run.state().name()
            );
            return Ok(());
        }
        let settings = record
            .policy
            .as_ref()
            .map(|policy| policy.settings.clone())
            .ok_or_else(|| {
                Failure::refused(
                    "run_policy_missing",
                    "The publication has no recorded run policy.",
                )
            })?;
        journal.note("resumed");
        return drive(&connection, &journal, record, &settings, None, ctx).await;
    }
    let state = record.progress.run.state();
    if !state.is_open() && record.told && !record.cleanup_pending {
        println!(
            "Run {key} is {}: there is nothing to go on with.",
            state.name()
        );
        return Ok(());
    }
    let dirs = GitDirs::at(&record.checkout).ok_or_else(|| {
        Failure::config(
            "no_checkout",
            format!(
                "The checkout of run {key}, {}, is gone.",
                record.checkout.display()
            ),
        )
    })?;
    let settings = saved_settings(&record, &dirs)?;
    let programs = (state.is_open() && record.progress.run.limit_before_work().is_none())
        .then(|| programs(&settings, ctx))
        .transpose()?;
    pin_policy(&journal, &mut record, &settings, programs.as_ref())?;
    if matches!(record.progress.run.state(), State::WaitingForAnswer(_)) && record.told {
        println!("Run {key} waits for your answer. {}", how_to_answer(key));
        return Ok(());
    }
    journal.note("resumed");
    drive(&connection, &journal, record, &settings, programs, ctx).await
}

/// Lists the runs on this machine, and settles each whose pull request was merged or closed.
///
/// # Errors
/// A [`Failure`] when local settings or settlement cannot be read or recorded.
pub async fn status(ctx: &Context) -> Result<(), Failure> {
    let locations = ctx.locations()?;
    let scope = match ctx.checkout()? {
        Some(checkout) => Some(CredentialKey {
            server: checkout.config().server.clone(),
            project: checkout.config().project.clone(),
        }),
        None => ctx.credentials()?.sole_key().map_err(|_| {
            Failure::config(
                "unreadable_credentials",
                "The project sign-in could not be read.",
            )
        })?,
    };
    let journals = scope.map_or_else(Vec::new, |key| {
        let state = StateDir::new(locations.state_dir(), &key);
        Journal::all(state.runs(), &principal(ctx))
    });
    let mut records = Vec::new();
    let mut connection = None;
    for journal in journals {
        let Ok(mut current) = journal.read() else {
            continue;
        };
        if journal.driver().is_none() {
            current.interrupt_stage();
        }
        let can_settle = current.publication.is_some() && publication::handoffs_complete(&current);
        if !matches!(current.progress.run.state(), State::WaitingForPerson(_)) || !can_settle {
            records.push(current);
            continue;
        }
        let _driving = match journal.settle() {
            Ok(Some(driving)) => driving,
            Ok(None) => {
                records.push(current);
                continue;
            }
            Err(error) => {
                tracing::debug!(error = %error, "a run's journal could not be locked");
                records.push(current);
                continue;
            }
        };
        let mut record = match journal.read() {
            Ok(record) => record,
            Err(error) => {
                tracing::debug!(error = %error, "a run's journal could not be read");
                continue;
            }
        };
        if let State::WaitingForPerson(pull_request) = record.progress.run.state().clone() {
            let connection = match &mut connection {
                Some(connection) => connection,
                slot => match ctx.connect().await {
                    Ok(connected) => slot.insert(connected),
                    Err(_) => {
                        records.push(record);
                        continue;
                    }
                },
            };
            let forge = GhForge::new(Path::new(GH), &record.checkout);
            if let Some(attempt) = &record.publication {
                if publication::handoffs_complete(&record) {
                    match forge.checked_status(&attempt.target, &pull_request) {
                        Ok(CheckedPrStatus::Open) => {
                            clear_status_read_failure(&journal, &mut record)?
                        }
                        Ok(state) => {
                            clear_status_read_failure(&journal, &mut record)?;
                            publication::settle_claims(
                                connection,
                                &journal,
                                &mut record,
                                &pull_request,
                                state,
                            )
                            .await?
                        }
                        Err(error) => {
                            record.status_read_failure =
                                Some(PendingNotice::forge(&error, PendingCode::StatusRead));
                            journal.note("pull_request_status_unavailable");
                            checkpoint(&journal, &record)?;
                        }
                    }
                }
                records.push(record);
                continue;
            }
        }
        records.push(record);
    }
    let summaries: Vec<_> = records.iter().map(summary).collect();
    ctx.printer.show(&summaries, || {
        if records.is_empty() {
            return "No runs on this machine.".to_owned();
        }
        records
            .iter()
            .map(|record| {
                let mut shown = line(record);
                shown.push('\n');
                write_stages(&mut shown, record);
                shown
            })
            .collect::<Vec<_>>()
            .join("\n")
    });
    Ok(())
}

/// Prints the log of the run `key`.
///
/// # Errors
/// A [`Failure`] when there is no such run.
pub fn log(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let locations = ctx.locations()?;
    let runs = Journal::all_under(locations.state_dir(), key, principal(ctx));
    let (record, events) = runs
        .iter()
        .find_map(|journal| {
            let mut record = journal.read().ok()?;
            if journal.driver().is_none() {
                record.interrupt_stage();
            }
            Some((record, journal.log().unwrap_or_default()))
        })
        .ok_or_else(|| no_run(key))?;
    let report = summary(&record);
    ctx.printer.show(
        &serde_json::json!({"run": report, "events": events.lines().collect::<Vec<_>>()}),
        || {
            let mut text = events;
            write_stages(&mut text, &record);
            let _ = writeln!(text, "{}", line(&record));
            text
        },
    );
    Ok(())
}

/// Stops a run: the process at its work is asked to end it, or, with none at it, it is ended here.
///
/// # Errors
/// A [`Failure`] when the server cannot be reached, the run does not exist, or its process cannot
/// be asked.
pub async fn stop(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    if let Some(process) = journal.driver() {
        return ask_to_stop(key, &journal, process).await;
    }
    let _driving = lock_run(&journal, key)?;
    let mut record = read(&journal, key)?;
    if record.publication.is_some() {
        return Err(Failure::refused(
            "publication_already_started",
            "Publication may already have reached the forge. Resume the run to reconcile it.",
        ));
    }
    let state = record.progress.run.state().clone();
    if !state.is_open() && record.told && !record.cleanup_pending {
        println!("Run {key} is {}: there is nothing to stop.", state.name());
        return Ok(());
    }
    journal.note("stopped with no process at its work");
    record.interrupt_stage();
    if state.is_open() {
        record.progress.run = settle(&record.progress.run, Step::Stopped);
        record.told = false;
        checkpoint(&journal, &record)?;
    }
    let trees = Trees::new(&record.checkout, &runs_root(&record.checkout));
    tell(&connection, &trees, &journal, &mut record).await?;
    checkpoint(&journal, &record)?;
    println!("{}", line(&record));
    Ok(())
}

/// How long `yw run stop` waits, beyond the grace an agent has, for the process at a run's work to
/// end it.
const STOP_WAIT: Duration = Duration::from_secs(30);

/// Asks `process`, at the run's work, to stop it, and waits for it to.
async fn ask_to_stop(key: &RunKey, journal: &Journal, process: u32) -> Result<(), Failure> {
    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;
    let pid = i32::try_from(process).map_err(|_| driven(key, Some(process)))?;
    kill(Pid::from_raw(pid), Signal::SIGTERM).map_err(|error| {
        Failure::config(
            "unstoppable_run",
            sentence(&format!(
                "process {process} at the work of run {key} cannot be asked to stop it: {error}"
            )),
        )
    })?;
    journal.note(&format!("process {process} was asked to stop it"));
    let deadline = Instant::now() + Agents::GRACE + STOP_WAIT;
    while Instant::now() < deadline {
        if let Ok(Some(_ended)) = journal.drive() {
            let record = read(journal, key)?;
            println!("{}", line(&record));
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    println!(
        "Run {key} was asked to stop; process {process} has not ended it yet. yw run status shows when it has."
    );
    Ok(())
}

/// A flag raised by the signals that would end the process. Another of them changes nothing: the
/// run still ends its agent or check before the process ends, so none is left at work in its tree.
fn stop_on_signals() -> Arc<AtomicBool> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    use signal_hook::flag;
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGTERM, SIGINT, SIGHUP] {
        if let Err(error) = flag::register(signal, Arc::clone(&stop)) {
            tracing::debug!(error = %error, "a signal that stops a run could not be caught");
        }
    }
    stop
}

/// Does the locked run's work from its state on and tells the server how it ended.
async fn drive(
    connection: &Connection,
    journal: &Journal,
    mut record: Record,
    settings: &RunSettings,
    programs: Option<Programs<'_>>,
    ctx: &Context,
) -> Result<(), Failure> {
    let key = record.progress.run.key().clone();
    record.interrupt_stage();
    let stop = stop_on_signals();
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
    let budget = if record.publication.is_some() {
        remaining.max(Duration::from_secs(120))
    } else {
        remaining
    };
    let deadline = Instant::now()
        .checked_add(budget)
        .ok_or_else(|| Failure::config("invalid_run_time", "The run time is too large."))?;
    let trees = Trees::new(&record.checkout, &runs_root(&record.checkout))
        .with_budget(deadline, Arc::clone(&stop));
    if let Some(programs) = programs
        && record.progress.run.state().is_working()
    {
        check_selected_isolations(&programs)?;
        let (implementer, reviewer) = (programs.implementer, programs.reviewer);
        let forge = GhForge::for_base(Path::new(GH), &trees, &settings.base)
            .map_err(|error| Failure::config("forge_target", sentence(&error.to_string())))?
            .with_budget(deadline, Arc::clone(&stop));
        if *record.progress.run.state() == State::Preparing
            && record.progress.run.workplace().is_none()
        {
            let (stage, started) = begin_stage(journal, &mut record, Stage::Workspace)?;
            let step = if stop.load(Ordering::Relaxed) {
                Step::Stopped
            } else {
                prepare(connection, &trees, journal, &mut record, settings, ctx).await?
            };
            record.stage(StageEvent::Finished(
                stage.finished(started.elapsed(), StageResult::step(&step)),
            ));
            record.progress.run = settle(&record.progress.run, step);
            if record.progress.run.workplace().is_some() {
                record.preparing_tree = None;
            }
            checkpoint(journal, &record)?;
        }
        if let Some(place) = record.progress.run.workplace() {
            standalone_tree(&record, &place.tree)?;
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
                record.primary = Some(publication::linked(detail, claim));
                checkpoint(journal, &record)?;
            }
        }
        let issues = match publication::issues_for_run(&record, settings, &forge) {
            Ok(issues) => issues,
            Err(error) if record.progress.run.state().is_working() => {
                tracing::debug!(
                    code = error.code,
                    "the run's issue references could not be verified"
                );
                record.progress.run = settle(
                    &record.progress.run,
                    broken("the run's issue references could not be verified".to_owned()),
                );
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
            Arc::clone(&stop),
        )
        .with_isolations(&programs.isolations);
        let checker = Checker::new(
            Environment::new(&own, &settings.variables),
            Agents::GRACE,
            Arc::clone(&stop),
        );
        let checkout = record.checkout.clone();
        let pinned = policy(settings, &programs);
        let policy_check = || verify_active_policy(&checkout, &pinned, ctx);
        let publisher = Publisher::new(&trees, &forge).with_policy_check(&policy_check);
        let records = journal.records();
        let rounds = Rounds {
            agents: &agents,
            checker: &checker,
            trees: &trees,
            publisher: &publisher,
            implementer,
            reviewer,
            settings,
            records: &records,
            stop: &stop,
        };
        let (title, text) = (record.title.clone(), record.text.clone());
        let item = ItemBrief {
            id: record.item(),
            title: &title,
            text: &text,
        };
        // The rounds wait on processes for as long as the run's time; nothing else runs meanwhile.
        while record.progress.run.state().is_working() {
            let progress = record.progress.clone();
            record.progress = rounds
                .work_for_publication(
                    &item,
                    progress,
                    if settings.refs { &issues } else { &[] },
                    &mut |progress, stage| {
                        let changed_state = record.progress.run.state() != progress.run.state();
                        record.progress = progress.clone();
                        if let Some(stage) = stage {
                            record.stage(stage);
                        }
                        journal.write(&record)?;
                        if changed_state {
                            journal.note(&describe(&record));
                        }
                        Ok(())
                    },
                )
                .map_err(|error| unwritable(&key, &error))?;
            if *record.progress.run.state() != State::Publishing {
                break;
            }
            if let Err(failure) = publication::verify_claims(connection, &record).await {
                publication::pending(journal, &mut record, failure.message)?;
                break;
            }
            publication::intent(journal, &mut record, &rounds, &forge, &issues)?;
            if record.publication.is_some() || *record.progress.run.state() == State::Publishing {
                break;
            }
        }
    }
    if record.publication.is_some() {
        if *record.progress.run.state() == State::Publishing {
            let forge = GhForge::for_base(Path::new(GH), &trees, &settings.base)
                .map_err(publication::forge_failure)?
                .with_budget(deadline, Arc::clone(&stop));
            let checkout = record.checkout.clone();
            let pinned = record.policy.clone();
            let policy_check = || {
                let pinned = pinned
                    .as_ref()
                    .ok_or_else(|| "the recorded publication policy is missing".to_owned())?;
                verify_active_policy(&checkout, pinned, ctx)
            };
            let publisher = Publisher::new(&trees, &forge).with_policy_check(&policy_check);
            let (stage, started) = begin_stage(journal, &mut record, Stage::Publishing)?;
            publication::advance(
                connection,
                journal,
                &mut record,
                &trees,
                &forge,
                &publisher,
                settings,
            )
            .await?;
            let result = if *record.progress.run.state() == State::Rechecking {
                StageResult::RecheckRequired
            } else if record.pending.is_some() {
                StageResult::Pending
            } else {
                StageResult::Passed
            };
            record.stage(StageEvent::Finished(
                stage.finished(started.elapsed(), result),
            ));
            checkpoint(journal, &record)?;
        }
        let forge =
            GhForge::new(Path::new(GH), &record.checkout).with_budget(deadline, Arc::clone(&stop));
        if stop.load(Ordering::Relaxed) || Instant::now() >= deadline {
            if record.pending.is_none()
                && (!publication::handoffs_complete(&record) || publication::label_pending(&record))
            {
                record.pending = Some(PublicationPending::Notice(PendingNotice::new(
                    PendingCode::HandoffInterrupted,
                )));
                checkpoint(journal, &record)?;
            }
        } else {
            publication::handoff(connection, journal, &mut record, &forge).await?;
        }
        if publication::handoffs_complete(&record) {
            remove_tree(&trees, journal, &mut record)?;
        }
    } else if !record.told || record.cleanup_pending {
        tell(connection, &trees, journal, &mut record).await?;
        checkpoint(journal, &record)?;
    }
    println!("{}", line(&record));
    if let State::WaitingForAnswer(questions) = record.progress.run.state() {
        print!("{}", numbered(questions));
        println!("{}", how_to_answer(&key));
    }
    Ok(())
}

/// Answers what run `key`'s agent asked, in `answer` (`-` reads it from standard input), and goes
/// on with the run.
///
/// # Errors
/// A [`Failure`] when the run asks nothing, the answer is empty or too long, or the server cannot
/// be reached.
pub async fn answer(key: &RunKey, answer: String, ctx: &Context) -> Result<(), Failure> {
    check_recorded_worktree(key, ctx)?;
    let answer = if answer == "-" {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin().lock(), &mut text).map_err(|_| {
            Failure::config(
                "no_answer",
                "The answer could not be read from standard input.",
            )
        })?;
        text
    } else {
        answer
    };
    let answer = answer.trim().to_owned();
    let invalid_answer = || {
        Failure::config(
            "invalid_answer",
            format!(
                "An answer is 1 to {} characters.",
                NoteText::LONGEST - "Answer to run :\n".len() - key.as_str().len()
            ),
        )
    };
    if answer.is_empty() {
        return Err(invalid_answer());
    }
    let note = NoteText::parse(&format!("Answer to run {key}:\n{answer}"))
        .map_err(|_| invalid_answer())?;
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let _driving = lock_run(&journal, key)?;
    let mut record = read(&journal, key)?;
    require_recorded_worktree(&record)?;
    if !matches!(record.progress.run.state(), State::WaitingForAnswer(_)) {
        return Err(Failure::refused(
            "nothing_asked",
            format!(
                "Run {key} asks nothing: it is {}.",
                record.progress.run.state().name().replace('_', " ")
            ),
        ));
    }
    let dirs = GitDirs::at(&record.checkout).ok_or_else(|| {
        Failure::config(
            "no_checkout",
            format!(
                "The checkout of run {key}, {}, is gone.",
                record.checkout.display()
            ),
        )
    })?;
    let settings = saved_settings(&record, &dirs)?;
    let reached = record.progress.run.limit_before_agent();
    let programs = reached
        .is_none()
        .then(|| programs(&settings, ctx))
        .transpose()?;
    pin_policy(&journal, &mut record, &settings, programs.as_ref())?;
    if let Some(limit) = reached {
        record.progress.run = settle(&record.progress.run, limit_reached(limit));
        record.told = false;
        checkpoint(&journal, &record)?;
        return drive(&connection, &journal, record, &settings, None, ctx).await;
    }
    let item = record.item();
    connection
        .client
        .note_run_turn(
            item,
            key.as_str(),
            record.progress.run.asked(),
            RunNoteKind::Answer,
            note.as_str(),
        )
        .await
        .map_err(|error| connection.failed(error))?;
    lift_question(&connection, &journal, &mut record, "was answered").await?;
    let step = match claim(&connection, &record).await {
        Ok(claimed) => {
            remember_claim(&connection, &mut record, claimed).await?;
            Step::Answered(answer)
        }
        Err(failure) => {
            tracing::debug!(code = failure.code, "the item could not be claimed again");
            broken("the item could not be claimed again".to_owned())
        }
    };
    record.progress.run = settle(&record.progress.run, step);
    record.told = false;
    checkpoint(&journal, &record)?;
    drive(&connection, &journal, record, &settings, programs, ctx).await
}

/// The command that answers run `key`.
fn how_to_answer(key: &RunKey) -> String {
    format!(
        "Answer with yw run answer {key} \"<your answer>\", or stop the run with yw run stop {key}."
    )
}

/// `questions`, one numbered line each.
fn numbered(questions: &Questions) -> String {
    questions
        .all()
        .iter()
        .enumerate()
        .fold(String::new(), |mut text, (at, question)| {
            let _ = writeln!(text, "{}. {question}", at + 1);
            text
        })
}

/// The run's tree, a branch the member may push, and its claim; the step that says how that went.
async fn prepare(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
    settings: &RunSettings,
    ctx: &Context,
) -> Result<Step, Failure> {
    let run = &record.progress.run;
    let path = runs_root(&record.checkout).join(run.key().as_str());
    let place = if let Some(place) = record.preparing_tree.clone() {
        standalone_tree(record, &place.tree)?;
        if !place.tree.is_dir() {
            return Ok(broken("the run's prepared worktree is missing".to_owned()));
        }
        place
    } else {
        if standalone_tree(record, &path).is_err() || path.exists() {
            return Ok(broken(
                "the run's worktree location is unavailable".to_owned(),
            ));
        }
        let made = branch_for(
            &connection.me.member.handle,
            &run.item().to_string(),
            "work",
        )
        .and_then(|branch| trees.make(run.key(), &branch, &settings.base));
        let place = match made {
            Ok(place) => place,
            Err(error) => {
                tracing::debug!(%error, "the assigned tree could not be made");
                return Ok(broken("its tree could not be made".to_owned()));
            }
        };
        record.preparing_tree = Some(place.clone());
        if let Err(error) = journal.write(record) {
            let _ = trees.remove(&place.tree);
            return Err(unwritable(run.key(), &error));
        }
        place
    };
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
    if let Err(refusal) = check_push(&push, to, ctx).await {
        tracing::debug!(code = refusal.code, "the branch cannot be pushed");
        return Ok(broken("its branch cannot be pushed".to_owned()));
    }
    if record.claim_session.is_none() {
        let session = connection
            .register("cli", record.progress.run.key().as_str(), false)
            .await?;
        record.claim_session = Some(session.session_id);
        checkpoint(journal, record)?;
    }
    let step = match claim_on(connection, record, &place.branch).await {
        Ok(claimed) => match remember_claim(connection, record, claimed).await {
            Ok(()) => Step::Assigned(place),
            Err(failure) => {
                tracing::debug!(code = failure.code, "the claim could not be recorded");
                broken("the claim could not be recorded".to_owned())
            }
        },
        Err(failure) => {
            tracing::debug!(code = failure.code, "the item could not be claimed");
            broken("the item could not be claimed".to_owned())
        }
    };
    Ok(step)
}

/// Claims the run's item, or claims it again, with its areas and the branch of its tree.
async fn claim(connection: &Connection, record: &Record) -> Result<Claimed, Failure> {
    let Some(place) = record.progress.run.workplace() else {
        return Err(Failure::config(
            "no_workplace",
            "the run has no tree to claim the item for",
        ));
    };
    claim_on(connection, record, &place.branch).await
}

/// Claims the run's item with its areas and `branch`.
async fn claim_on(
    connection: &Connection,
    record: &Record,
    branch: &BranchName,
) -> Result<Claimed, Failure> {
    let named = NamedBranch::parse(branch.as_str())
        .map_err(|error| Failure::config("invalid_branch", error.to_string()))?;
    let branches = branch::branches(&[named], connection, &connection.me)?;
    let session = match record.claim_session {
        Some(session) => session,
        None => {
            connection
                .register("cli", record.progress.run.key().as_str(), false)
                .await?
                .session_id
        }
    };
    connection
        .client
        .claim(
            record.item(),
            &ClaimRequest {
                session_id: session,
                areas: record.areas.clone(),
                wide: None,
                kind: None,
                branches,
            },
        )
        .await
        .map_err(|error| connection.failed(error))
}

async fn remember_claim(
    connection: &Connection,
    record: &mut Record,
    claimed: Claimed,
) -> Result<(), Failure> {
    let item = record.item();
    let old_issue = record.primary.as_ref().and_then(|link| link.issue.clone());
    let ownership = OwnedClaim {
        session_id: claimed.claim.session_id,
        claimed_at: claimed.claim.claimed_at,
    };
    record.primary_ownership = (claimed.outcome == ClaimOutcome::New
        || record.primary_ownership == Some(ownership))
    .then_some(ownership);
    record.primary = Some(LinkedClaim {
        item,
        issue: old_issue,
        claimed_at: claimed.claim.claimed_at,
    });
    let issue = match claimed.issue {
        Some(Issue::Opened { reference, .. }) => Some(reference),
        _ => match claimed.item {
            Some(item) => item.external_ref,
            None => {
                connection
                    .client
                    .item(item)
                    .await
                    .map_err(|error| connection.failed(error))?
                    .item
                    .external_ref
            }
        },
    };
    if let Some(primary) = &mut record.primary {
        primary.issue = issue;
    }
    Ok(())
}

/// Puts the agent's questions on the item, as a note, and holds the item for a person meanwhile,
/// so that it leaves everybody's ready list. The claim and the tree stay.
async fn ask(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    questions: &Questions,
) -> Result<(), Failure> {
    if record.hold.is_some() {
        return Ok(());
    }
    let run = &record.progress.run;
    let (key, item, turn) = (run.key(), run.item(), run.asked());
    let note = format!(
        "Run {key} asks:\n{}\nAnswer with: yw run answer {key} \"<your answer>\"\n\nQuestion turn {turn}.",
        numbered(questions)
    );
    let context = question_context(connection, item).await?;
    let existing_hold = find_question_hold(run, &context)?;
    connection
        .client
        .note_run_turn(item, key.as_str(), turn, RunNoteKind::Question, &note)
        .await
        .map_err(|error| connection.failed(error))?;
    let hold = match existing_hold {
        Some(hold) => hold,
        None => {
            let request = HoldRequest {
                until: HoldUntil::NeedsPerson {},
                text: question_hold_text(run),
            };
            let result = connection
                .client
                .hold(item, &request)
                .await
                .map_err(|error| connection.failed(error))?;
            let HoldRecorded::Hold { hold, .. } = result else {
                return Err(question_unconfirmed());
            };
            hold.id
        }
    };
    record.hold = Some(hold);
    checkpoint(journal, record)
}

async fn lift_question(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    action: &str,
) -> Result<(), Failure> {
    let run = &record.progress.run;
    let item = run.item();
    let reason = ReasonRequest {
        reason: format!("Run {} {action}", run.key()),
    };
    if record.hold.is_none() && run.asked() > 0 {
        let context = question_context(connection, item).await?;
        record.hold = find_question_hold(run, &context)?;
        if record.hold.is_some() {
            checkpoint(journal, record)?;
        }
    }
    if let Some(hold) = record.hold {
        if let Err(error) = connection.client.lift(item, hold, &reason).await
            && error.code() != "hold_not_found"
        {
            journal.note("question_hold_lift_pending");
            return Err(connection.failed(error));
        }
        record.hold = None;
        checkpoint(journal, record)?;
    }
    Ok(())
}

async fn question_context(
    connection: &Connection,
    item: yw_domain::ids::ItemId,
) -> Result<ItemContext, Failure> {
    connection
        .client
        .item(item)
        .await
        .map_err(|error| connection.failed(error))?
        .context
        .ok_or_else(question_unconfirmed)
}

fn legacy_question_hold_text(run: &Run) -> String {
    format!(
        "Run {} waits for the answers to its questions in a note",
        run.key()
    )
}

fn question_hold_text(run: &Run) -> String {
    format!("{} (turn {})", legacy_question_hold_text(run), run.asked())
}

fn find_question_hold(run: &Run, context: &ItemContext) -> Result<Option<HoldId>, Failure> {
    let text = question_hold_text(run);
    let legacy = legacy_question_hold_text(run);
    let mut matching = context.holds.iter().filter(|hold| {
        matches!(hold.kind, HoldKind::NeedsPerson(_))
            && (hold.text == text || (run.asked() == 1 && hold.text == legacy))
    });
    let found = matching.next().map(|hold| hold.id);
    if matching.next().is_some() || (found.is_none() && context.holds_left_out > 0) {
        return Err(question_unconfirmed());
    }
    Ok(found)
}

fn question_unconfirmed() -> Failure {
    Failure::refused(
        "question_handoff_unconfirmed",
        "The run cannot confirm its question note or hold. Inspect the item before retrying.",
    )
}

/// Tells the server how the run's work ended, and lets its tree go, keeping its branch.
async fn tell(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
) -> Result<(), Failure> {
    let run = &record.progress.run;
    let item = run.item();
    let told = match run.state().clone() {
        State::WaitingForAnswer(questions) => {
            match ask(connection, journal, record, &questions).await {
                Ok(()) => record.told = true,
                Err(failure) => {
                    tracing::debug!(
                        code = failure.code,
                        "the questions could not be put on the item"
                    );
                    journal.note("question_handoff_pending");
                }
            }
            return Ok(());
        }
        State::WaitingForPerson(pull_request) => {
            let detail = connection
                .client
                .item(item)
                .await
                .map_err(|error| connection.failed(error))?;
            let request = ReviewRequest {
                pr: pull_request.clone(),
                more: detail
                    .claim
                    .and_then(|claim| claim.review)
                    .is_some_and(|review| review.more),
                head: run.workplace().map(|place| place.branch.clone()),
            };
            connection.client.review(item, &request).await.map(|_| ())
        }
        State::Failed(_) | State::Stopped => {
            return tell_end(connection, trees, journal, record).await;
        }
        _ => return Ok(()),
    };
    match told {
        Ok(()) => record.told = true,
        Err(error) => {
            let failure = connection.failed(error);
            if run.workplace().is_none() {
                record.told = true;
            }
            tracing::debug!(
                code = failure.code,
                "the run's outcome could not be recorded on the server"
            );
            journal.note("server_handoff_pending");
            return Ok(());
        }
    }
    checkpoint(journal, record)?;
    remove_tree(trees, journal, record)
}

async fn tell_end(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
) -> Result<(), Failure> {
    if record.preparing_tree.is_some() && !record.cleanup_pending {
        record.cleanup_pending = true;
        checkpoint(journal, record)?;
    }
    let run = &record.progress.run;
    if let Some(place) = run
        .workplace()
        .filter(|place| !record.told && !keep_worktree(run.state()) && place.tree.exists())
        .cloned()
    {
        record.cleanup_pending = true;
        checkpoint(journal, record)?;
        standalone_tree(record, &place.tree)?;
        let issues = if let Some(policy) = &record.policy
            && policy.settings.refs
            && !trees.is_at(&place.tree, &place.base).unwrap_or_default()
        {
            let forge = GhForge::for_base(Path::new(GH), trees, &policy.settings.base)
                .map_err(publication::forge_failure)?;
            publication::issue_numbers(
                record,
                true,
                forge.target().map_err(publication::forge_failure)?.0,
            )?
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
    if !record.told {
        lift_question(connection, journal, record, "ended").await?;
        let release = match (&record.primary_ownership, record.claim_session) {
            (Some(owner), _) => Some(connection.client.release_owned(record.item(), owner).await),
            (None, Some(session)) => Some(
                connection
                    .client
                    .release_acquired(record.item(), session)
                    .await,
            ),
            (None, None) => None,
        };
        if let Some(Err(error)) = release
            && error.code() != "no_claim"
        {
            return Err(connection.failed(error));
        }
        record.told = true;
        checkpoint(journal, record)?;
    }
    remove_tree(trees, journal, record)
}

fn remove_tree(trees: &Trees, journal: &Journal, record: &mut Record) -> Result<(), Failure> {
    let run = &record.progress.run;
    if let Some(path) = run
        .workplace()
        .or(record.preparing_tree.as_ref())
        .filter(|place| !keep_worktree(run.state()) && place.tree.exists())
        .map(|place| place.tree.clone())
    {
        if !record.cleanup_pending {
            record.cleanup_pending = true;
            checkpoint(journal, record)?;
        }
        standalone_tree(record, &path)?;
        let (stage, started) = begin_stage(journal, record, Stage::Cleanup)?;
        let removed = trees.remove(&path).is_ok();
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
fn standalone_tree(record: &Record, path: &Path) -> Result<(), Failure> {
    if let Some(policy) = &record.policy {
        require_standalone(&policy.settings)?;
    }
    let invalid = || {
        Failure::refused(
            "run_tree_unowned",
            "The run cannot prove ownership of its standalone worktree. The tree was kept.",
        )
    };
    let root = runs_root(&record.checkout);
    if path != root.join(record.progress.run.key().as_str())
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

fn keep_worktree(state: &State) -> bool {
    matches!(state, State::Failed(RunFailure::WorkChanged(_)))
}

/// The run after `step`; a step its state cannot take ends it.
fn settle(run: &Run, step: Step) -> Run {
    stepped(run, step, Spent::default())
}

fn stepped(run: &Run, step: Step, spent: Spent) -> Run {
    match run.after(step, spent) {
        Ok(next) => next,
        Err(refused) => run
            .after(
                Step::Failed(RunFailure::Broken(refused.to_string())),
                Spent::default(),
            )
            .unwrap_or_else(|_| run.clone()),
    }
}

fn broken(why: String) -> Step {
    Step::Failed(RunFailure::Broken(why))
}

fn limit_reached(limit: Limit) -> Step {
    Step::Failed(RunFailure::Limit(limit))
}

fn lock_run(journal: &Journal, key: &RunKey) -> Result<Driving, Failure> {
    journal
        .drive()
        .map_err(|error| unwritable(key, &error))?
        .ok_or_else(|| driven(key, journal.driver()))
}

fn checkpoint(journal: &Journal, record: &Record) -> Result<(), Failure> {
    journal
        .write(record)
        .map_err(|error| unwritable(record.progress.run.key(), &error))?;
    journal.note(&describe(record));
    Ok(())
}

fn begin_stage(
    journal: &Journal,
    record: &mut Record,
    stage: Stage,
) -> Result<(StageMetric, Instant), Failure> {
    let metric = StageMetric::started(stage, record.progress.run.fixes(), None);
    record.stage(StageEvent::Started(metric.clone()));
    journal
        .write(record)
        .map_err(|error| unwritable(record.progress.run.key(), &error))?;
    Ok((metric, Instant::now()))
}

/// Detects required pool mode before any server or journal changes.
fn check_recorded_worktree(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let locations = ctx.locations()?;
    for journal in Journal::all_under(locations.state_dir(), key, principal(ctx)) {
        if let Ok(record) = journal.read() {
            require_recorded_worktree(&record)?;
        }
    }
    Ok(())
}

fn require_recorded_worktree(record: &Record) -> Result<(), Failure> {
    if let Some(policy) = &record.policy {
        require_standalone(&policy.settings)?;
    }
    if let Some(dirs) = GitDirs::at(&record.checkout)
        && let Ok(current) = settings(&dirs)
    {
        require_standalone(&current)?;
    }
    Ok(())
}

fn saved_settings(record: &Record, dirs: &GitDirs) -> Result<RunSettings, Failure> {
    let mut current = settings(dirs)?;
    require_standalone(&current)?;
    // Work already underway keeps the allowances with which it started.
    current.limits = record.progress.run.limits();
    if record
        .policy
        .as_ref()
        .is_some_and(|policy| policy.settings != current)
    {
        return Err(changed_policy(record.progress.run.key()));
    }
    Ok(current)
}

fn policy(settings: &RunSettings, programs: &Programs<'_>) -> Policy {
    Policy {
        settings: settings.clone(),
        implementer: programs.implementer.name().to_owned(),
        reviewer: programs.reviewer.name().to_owned(),
        isolations: programs
            .isolations
            .iter()
            .map(|(command, profile)| ((*command).to_owned(), profile.identity.clone()))
            .collect(),
    }
}

fn pin_policy(
    journal: &Journal,
    record: &mut Record,
    settings: &RunSettings,
    programs: Option<&Programs<'_>>,
) -> Result<(), Failure> {
    let Some(programs) = programs else {
        return Ok(());
    };
    check_selected_isolations(programs)?;
    let selected = policy(settings, programs);
    if let Some(saved) = &record.policy {
        if *saved != selected {
            return Err(changed_policy(record.progress.run.key()));
        }
    } else {
        record.policy = Some(selected);
        journal
            .write(record)
            .map_err(|error| unwritable(record.progress.run.key(), &error))?;
    }
    Ok(())
}

fn check_selected_isolations(programs: &Programs<'_>) -> Result<(), Failure> {
    for profile in programs.isolations.values() {
        (profile.unchanged)()
            .map_err(|error| Failure::config("agent_isolation", sentence(&error.to_string())))?;
    }
    Ok(())
}

fn changed_policy(key: &RunKey) -> Failure {
    Failure::refused(
        "run_policy_changed",
        format!(
            "Run {key}'s policy changed. Restore its original run settings and hosts to continue, or stop it and start a new run."
        ),
    )
}

fn verify_active_policy(checkout: &Path, pinned: &Policy, ctx: &Context) -> Result<(), String> {
    let changed = || {
        "the run policy changed or could not be verified; start a new run with the intended settings".to_owned()
    };
    let dirs = GitDirs::at(checkout).ok_or_else(changed)?;
    let mut current = settings(&dirs).map_err(|_| changed())?;
    current.limits = pinned.settings.limits;
    if current != pinned.settings {
        return Err(changed());
    }
    let selected = programs(&current, ctx).map_err(|_| changed())?;
    if policy(&current, &selected) != *pinned {
        return Err(changed());
    }
    Ok(())
}

/// The programs a run of the repository works with, among those installed on the path.
fn programs(settings: &RunSettings, ctx: &Context) -> Result<Programs<'static>, Failure> {
    require_standalone(settings)?;
    let mut programs = select(
        settings.implementer.as_deref(),
        settings.reviewer.as_deref(),
        &|name| ctx.var(name),
    )
    .map_err(|error| Failure::config("no_agent_program", sentence(&error.to_string())))?;
    for (role, program, profile) in [
        (
            "implementer",
            programs.implementer,
            &settings.implementer_profile,
        ),
        ("reviewer", programs.reviewer, &settings.reviewer_profile),
    ] {
        program.validate_profile(profile).map_err(|error| {
            Failure::config(
                "invalid_run_settings",
                format!("run.{role}_profile for {}: {error}.", program.name()),
            )
        })?;
    }
    let locations = ctx.locations().ok();
    let own = |name: &str| run_variable(ctx, locations.as_ref(), name);
    let directory = GitDirs::around(&ctx.cwd).map_or_else(
        || ctx.cwd.clone(),
        |dirs| {
            dirs.main_work_tree()
                .unwrap_or_else(|| dirs.work_tree().to_owned())
        },
    );
    let mut validate = |program: &dyn yw_run::AgentProgram| {
        if let Some(profile) = program
            .isolation(&directory, &own, Duration::from_secs(8))
            .map_err(|error| {
                Failure::config("agent_isolation", format!("{} {error}.", program.name()))
            })?
        {
            programs.isolations.insert(program.command(), profile);
        }
        Ok::<(), Failure>(())
    };
    validate(programs.implementer)?;
    if programs.reviewer.command() != programs.implementer.command() {
        validate(programs.reviewer)?;
    }
    Ok(programs)
}

fn run_variable(
    ctx: &Context,
    locations: Option<&yw_client::locations::Locations>,
    name: &str,
) -> Option<OsString> {
    match (name, locations) {
        ("YW_CONFIG_DIR", Some(locations)) => locations
            .credentials_file()
            .parent()
            .map(|directory| directory.as_os_str().to_owned()),
        ("YW_STATE_DIR", Some(locations)) => Some(locations.state_dir().as_os_str().to_owned()),
        _ => ctx.var(name).map(OsString::from),
    }
}

/// Where the trees of a checkout's runs lie: beside it, as `<checkout>-runs`.
fn runs_root(checkout: &Path) -> PathBuf {
    let mut name = checkout
        .file_name()
        .map(std::ffi::OsStr::to_os_string)
        .unwrap_or_default();
    name.push("-runs");
    checkout.with_file_name(name)
}

#[derive(Serialize)]
#[serde(untagged)]
enum Reason {
    State(&'static str),
    Failure(StageResult),
}

#[derive(Serialize)]
struct Summary<'a> {
    run: &'a str,
    item: u64,
    state: &'static str,
    reason: Reason,
    rounds: u32,
    worked_ms: u64,
    cost_micros: Option<u64>,
    known_tokens: u64,
    tokens_unknown: bool,
    cleanup: &'static str,
    publication_http_status: Option<u16>,
    publication_retry_after_seconds: Option<u64>,
    publication_pending_detail: Option<PendingNotice>,
    stages: &'a [StageMetric],
}

fn summary(record: &Record) -> Summary<'_> {
    let run = &record.progress.run;
    let spent = run.spent();
    let state = run.state().name();
    let pending = record
        .status_read_failure
        .or_else(|| record.pending.as_ref().map(PublicationPending::notice));
    let reason = match run.state() {
        State::Failed(failure) => Reason::Failure(StageResult::failure(failure)),
        _ if pending.is_some() => Reason::State("publication_pending"),
        _ => Reason::State(state),
    };
    Summary {
        run: run.key().as_str(),
        item: run.item().0,
        state,
        reason,
        rounds: run.fixes(),
        worked_ms: u64::try_from(spent.worked().whole_milliseconds()).unwrap_or_default(),
        cost_micros: spent.cost().map(yw_run::Money::micros),
        known_tokens: spent.known_tokens(),
        tokens_unknown: spent.tokens_unknown() || !record.safe_diagnostics,
        cleanup: if record.cleanup_pending {
            "pending"
        } else if keep_worktree(run.state()) {
            "retained"
        } else {
            "none_pending"
        },
        publication_http_status: pending.and_then(|notice| notice.http_status),
        publication_retry_after_seconds: pending.and_then(|notice| notice.retry_after_seconds),
        publication_pending_detail: pending,
        stages: &record.stages,
    }
}

/// One line for the run: its key, its item, where it stands, what it took.
fn line(record: &Record) -> String {
    let run = &record.progress.run;
    let minutes = run.spent().worked().whole_minutes();
    let cost = run.spent().cost().map_or_else(
        || "cost unknown".to_owned(),
        |cost| {
            format!(
                "${}.{:02}",
                cost.micros() / 1_000_000,
                cost.micros() % 1_000_000 / 10_000
            )
        },
    );
    let summary = summary(record);
    let pending = summary
        .publication_pending_detail
        .map_or_else(String::new, |notice| {
            if let Some(seconds) = notice.retry_after_seconds {
                return format!(" (publication pending, retry after at least {seconds} seconds)");
            }
            if let Some(status) = notice.http_status {
                return format!(" (publication pending, HTTP {status})");
            }
            match notice.code {
                PendingCode::StatusRead => {
                    " (publication pending, pull request status unavailable)"
                }
                PendingCode::CreateUncertain => {
                    " (publication pending, confirm creation on the forge)"
                }
                PendingCode::HandoffInterrupted => " (publication pending, handoff interrupted)",
                _ => " (publication pending)",
            }
            .to_owned()
        });
    let tokens = if summary.tokens_unknown {
        format!("{} known, total unknown", summary.known_tokens)
    } else {
        summary.known_tokens.to_string()
    };
    let reason = serde_json::to_string(&summary.reason).unwrap_or_default();
    format!(
        "{}  #{}  {}{pending}  {minutes} min, {cost}, {} fix rounds, {tokens} tokens, reason {reason}, cleanup {}",
        run.key().as_str(),
        run.item(),
        describe(record),
        summary.rounds,
        summary.cleanup,
    )
}

fn clear_status_read_failure(journal: &Journal, record: &mut Record) -> Result<(), Failure> {
    let clear_legacy = record
        .pending
        .as_ref()
        .is_some_and(|pending| pending.notice().code == PendingCode::StatusRead);
    if record.status_read_failure.take().is_some() || clear_legacy {
        if clear_legacy {
            record.pending = None;
        }
        checkpoint(journal, record)?;
    }
    Ok(())
}

fn write_stages(text: &mut String, record: &Record) {
    for metric in &record.stages {
        if let Ok(metric) = serde_json::to_string(metric) {
            let _ = writeln!(text, "{metric}");
        }
    }
}

/// Where a run stands, as a person reads it.
fn describe(record: &Record) -> String {
    match record.progress.run.state() {
        State::WaitingForPerson(pull_request) => format!("waits for you on {pull_request}"),
        State::WaitingForAnswer(questions) => match questions.all().len() {
            1 => "waits for your answer to its question".to_owned(),
            many => format!("waits for your answer to its {many} questions"),
        },
        State::Merged(pull_request) => format!("merged as {pull_request}"),
        State::Rejected(pull_request) => format!("{pull_request} was closed without a merge"),
        State::Failed(RunFailure::Limit(Limit::Time)) => "failed: its time was up".to_owned(),
        State::Failed(RunFailure::Limit(Limit::RoleTime)) => {
            "failed: its agent exceeded the role timeout".to_owned()
        }
        State::Failed(RunFailure::Limit(Limit::Budget)) => {
            "failed: its budget was spent".to_owned()
        }
        State::Failed(RunFailure::Limit(Limit::Tokens)) => {
            "failed: its token budget was spent".to_owned()
        }
        State::Failed(RunFailure::Limit(Limit::UnknownTokens)) => {
            "failed: its token usage is unknown".to_owned()
        }
        State::Failed(RunFailure::NoRoundsLeft) => {
            "failed: the work was still sent back when its fix rounds were spent".to_owned()
        }
        State::Failed(RunFailure::ReviewerChangedTheWork) => {
            "failed: the reviewer changed the work".to_owned()
        }
        State::Failed(RunFailure::AgentFailed) => {
            "failed: the agent did not return a usable response; see its private records".to_owned()
        }
        State::Failed(RunFailure::WorkChanged(why)) if record.safe_diagnostics => {
            format!("failed: {why}; the worktree was kept")
        }
        State::Failed(RunFailure::Broken(why)) if record.safe_diagnostics => {
            format!("failed: {why}")
        }
        State::Failed(RunFailure::WorkChanged(_)) => {
            "failed: the work changed; the worktree was kept".to_owned()
        }
        State::Failed(RunFailure::Broken(_)) => "failed: see its private records".to_owned(),
        other => other.name().replace('_', " "),
    }
}

fn read(journal: &Journal, key: &RunKey) -> Result<Record, Failure> {
    journal.read().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => no_run(key),
        _ => Failure::config(
            "unreadable_run",
            sentence(&format!("run {} cannot be read: {error}", key.as_str())),
        ),
    })
}

fn driven(key: &RunKey, process: Option<u32>) -> Failure {
    let by = process.map_or_else(
        || "another process".to_owned(),
        |id| format!("process {id}"),
    );
    Failure::refused(
        "run_at_work",
        format!("Run {key} is at work in {by}; yw run stop {key} stops it."),
    )
}

fn no_run(key: &RunKey) -> Failure {
    Failure::config(
        "no_such_run",
        format!(
            "There is no run {} on this machine; yw run status lists them.",
            key.as_str()
        ),
    )
}

fn unwritable(key: &RunKey, error: &std::io::Error) -> Failure {
    Failure::config(
        "unwritable_run",
        sentence(&format!(
            "run {} cannot be written down: {error}",
            key.as_str()
        )),
    )
}

fn principal(ctx: &Context) -> Principal {
    Principal::from_env(&|name| ctx.var(name))
}
