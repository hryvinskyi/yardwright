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
    ClaimOutcome, ClaimRequest, Claimed, HoldRecorded, Issue, OwnedClaim, ReasonRequest,
    RunNoteKind,
};
use yw_client::credentials::CredentialKey;
use yw_client::git_dirs::GitDirs;
use yw_client::paths::same_dir;
use yw_client::private_file::Principal;
use yw_client::state::StateDir;
use yw_client::worktree_pool::{marker_file, read_settings};
use yw_domain::commit::CommitSha;
use yw_domain::ids::SessionId;
use yw_domain::item::{ItemKey, NoteText};
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_run::{
    Failure as RunFailure, ItemBrief, Limit, Questions, Run, RunKey, Spent, State, Step,
    Unfinished, commit_message,
};
use yw_run_local::{
    Agents, CheckedPrStatus, Checker, Environment, GhForge, ObservedPull, Programs, Progress,
    Publisher, Rounds, RunSettings, Stage, StageEvent, StageMetric, StageResult, Trees,
    WorktreeMode, branch_for,
};

use super::diagnostics::{require_pool, select, settings, usable_settings};
use super::journal::{
    Destination, Driving, Journal, LinkedClaim, PendingCode, PendingNotice, Policy,
    PublicationPending, Record,
};
use super::lease::{Lease, UNHEARD_LIMIT};
use crate::commands::check::push::{PushedTo, check_push};
use crate::commands::work::branch::{self, NamedBranch};
use crate::context::{Connection, Context};
use crate::failure::{Failure, Kind, sentence};

/// The program a run reaches GitHub through, as the person signed in to it.
const GH: &str = "gh";

#[path = "ci.rs"]
mod ci;
#[path = "legacy_review.rs"]
mod legacy_review;
#[path = "publication.rs"]
mod publication;
#[path = "watch.rs"]
mod watch;
pub(super) use watch::watch;

/// Starts a run of the item `key`, its claim declaring the item's areas and `areas`.
///
/// # Errors
/// A [`Failure`] when the run cannot start; one that started ends in its journal instead.
pub async fn start(
    key: &ItemKey,
    areas: Vec<String>,
    related: Vec<ItemKey>,
    wait_for_answers: bool,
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
    let settings = usable_settings(&dirs)?;
    require_pool(&dirs, settings.worktree)?;
    let programs = programs(&settings, ctx)?;
    let trees = Trees::new(&checkout, &runs_root(&checkout));
    let forge = checkout_forge(&trees, &settings)?;
    let (repository, base) = forge.target().map_err(publication::forge_failure)?;
    let destination = Destination::new(repository, base);
    let connection = ctx.connect().await?;
    if wait_for_answers {
        watch::supported(&connection).await?;
    }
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
        if held.claim.run.is_some() {
            return Err(Failure::refused(
                "related_claim_managed",
                format!("Work item #{item} belongs to another managed run."),
            ));
        }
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
    let initial = InitialRun {
        title: detail.item.title.to_string(),
        text: detail
            .context
            .as_ref()
            .map(|context| context.summary.clone())
            .unwrap_or_default(),
        checkout,
        areas: declared.into_iter().collect(),
        run: Run::new(key.clone(), item, settings.limits),
        policy: policy(&settings, &programs),
        related: linked,
        destination,
    };
    let journal = Journal::of(connection.state.runs(), &key, principal(ctx));
    let driving = lock_run(&journal, &key)?;
    let record = initial
        .persist(|record| journal.write(record))
        .map_err(|error| unwritable(&key, &error))?;
    journal.note(&format!("started for #{item}"));
    println!("Run {key} of #{item} started; yw run log {key} shows what it does.");
    let (stop, _signals) = stop_on_signals(&journal);
    drive(
        &connection,
        &journal,
        record,
        &settings,
        Some(programs),
        ctx,
        Arc::clone(&stop),
    )
    .await?;
    drop(driving);
    if wait_for_answers {
        let connection = connection.forgetful();
        watch::wait(&key, &connection, &journal, ctx, stop, true).await?;
    }
    Ok(())
}

// A new run always has a destination. Only a journal from an older client can lack one.
struct InitialRun {
    title: String,
    text: String,
    checkout: PathBuf,
    areas: Vec<String>,
    run: Run,
    policy: Policy,
    related: Vec<LinkedClaim>,
    destination: Destination,
}

impl InitialRun {
    fn persist(
        self,
        write: impl FnOnce(&Record) -> std::io::Result<()>,
    ) -> std::io::Result<Record> {
        let record = Record {
            title: self.title,
            text: self.text,
            checkout: self.checkout,
            areas: self.areas,
            progress: Progress {
                run: self.run,
                session: None,
                title: String::new(),
                summary: String::new(),
                assumptions: Vec::new(),
                reply: String::new(),
            },
            preparing_tree: None,
            lease: None,
            policy: Some(self.policy),
            told: false,
            hold: None,
            remote_answer: None,
            related: self.related,
            primary: None,
            claim_session: None,
            claim_in_flight: false,
            primary_ownership: None,
            destination: Some(self.destination),
            publication: None,
            standing: None,
            text_of: Vec::new(),
            ci: None,
            acknowledged: BTreeSet::new(),
            settled: BTreeSet::new(),
            labeled: false,
            pending: None,
            status_read_failure: None,
            stages: Vec::new(),
            safe_diagnostics: true,
            cleanup_pending: false,
        };
        write(&record)?;
        Ok(record)
    }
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
        if publication::clear_handoff_pending(&mut record) {
            checkpoint(&journal, &record)?;
        }
        if !matches!(
            record.progress.run.state(),
            State::Merged(_) | State::Rejected(_)
        ) {
            let current = usable_settings(&checkout_of(&record)?)?;
            wait_as_now(&mut record, &current);
            checkpoint(&journal, &record)?;
        }
        let tree_remains = if pooled(&record) {
            record.lease.is_some()
        } else {
            record
                .progress
                .run
                .workplace()
                .is_some_and(|place| place.tree.exists())
        };
        if !record.cleanup_pending
            && !tree_remains
            && !publication::label_pending(&record)
            && record.text_of.is_empty()
            && !ci::due(&record)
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
        claim_held_up(&connection, &journal, &mut record, ctx).await?;
        journal.note("resumed");
        let (stop, _signals) = stop_on_signals(&journal);
        return drive(&connection, &journal, record, &settings, None, ctx, stop).await;
    }
    if let State::WaitingForPerson(pull) = record.progress.run.state().clone()
        && !ended_on_standing(&record)
    {
        reconcile_review(&connection, &journal, &mut record, &pull).await?;
        println!("{}", line(&record));
        return Ok(());
    }
    let state = record.progress.run.state().clone();
    if !state.is_open() && record.told && !record.cleanup_pending && !ended_on_standing(&record) {
        println!(
            "Run {key} is {}: there is nothing to go on with.",
            state.name()
        );
        return Ok(());
    }
    let dirs = checkout_of(&record)?;
    let settings = saved_settings(&mut record, &dirs)?;
    let programs = (state.is_open() && record.progress.run.limit_before_work().is_none())
        .then(|| programs(&settings, ctx))
        .transpose()?;
    pin_policy(&journal, &mut record, &settings, programs.as_ref())?;
    if matches!(record.progress.run.state(), State::WaitingForAnswer(_)) && record.told {
        println!("Run {key} waits for your answer. {}", how_to_answer(key));
        return Ok(());
    }
    claim_held_up(&connection, &journal, &mut record, ctx).await?;
    journal.note("resumed");
    let (stop, _signals) = stop_on_signals(&journal);
    drive(
        &connection,
        &journal,
        record,
        &settings,
        programs,
        ctx,
        stop,
    )
    .await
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
        let can_settle = (current.publication.is_none() && current.standing.is_none())
            || publication::handoffs_complete(&current);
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
            reconcile_review(connection, &journal, &mut record, &pull_request).await?;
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

async fn reconcile_review(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    pull: &PrRef,
) -> Result<(), Failure> {
    let observed = match &record.publication {
        Some(attempt) if publication::handoffs_complete(record) => {
            GhForge::new(Path::new(GH), &record.checkout)
                .checked_pull(&attempt.target, pull)
                .map_err(|error| PendingNotice::forge(&error, PendingCode::StatusRead))
        }
        Some(_) => return Ok(()),
        None => match legacy_review::observe(record, pull) {
            Ok((attempt, observed)) => {
                record.publication = Some(attempt);
                record.acknowledged.insert(record.item());
                checkpoint(journal, record)?;
                Ok(observed)
            }
            Err(notice) => Err(notice),
        },
    };
    match observed {
        Ok(observed) => {
            clear_status_read_failure(journal, record)?;
            if observed.status != CheckedPrStatus::Open {
                publication::settle_claims(connection, journal, record, pull, &observed).await?;
            }
        }
        Err(notice) if record.status_read_failure != Some(notice) => {
            record.status_read_failure = Some(notice);
            journal.note(if notice.code == PendingCode::LegacyEvidenceMissing {
                "legacy_publication_evidence_missing"
            } else {
                "pull_request_status_unavailable"
            });
            checkpoint(journal, record)?;
        }
        Err(_) => {}
    }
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
    let _driving = match journal.driver() {
        None => lock_run(&journal, key)?,
        Some(process) => match ask_to_stop(key, &journal, process).await? {
            None => return Ok(()),
            Some(driving) => {
                let record = read(&journal, key)?;
                if !matches!(record.progress.run.state(), State::WaitingForAnswer(_)) {
                    println!("{}", line(&record));
                    return Ok(());
                }
                // The process only watched for an answer, and leaves the run as it found it.
                driving
            }
        },
    };
    let mut record = read(&journal, key)?;
    let state = record.progress.run.state().clone();
    if record.publication.is_some() && !matches!(state, State::WaitingForCi(_)) {
        return Err(Failure::refused(
            "publication_already_started",
            "Publication may already have reached the forge. Resume the run to reconcile it.",
        ));
    }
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
    tell(&connection, &trees, &journal, &mut record, ctx).await?;
    checkpoint(&journal, &record)?;
    println!("{}", line(&record));
    Ok(())
}

/// How long `yw run stop` waits, beyond the grace an agent has, for the process at a run's work to
/// end it.
const STOP_WAIT: Duration = Duration::from_secs(30);

/// Asks `process`, at the run's work, to stop it, and waits for it to. The lock it left, or none
/// while it still holds it.
async fn ask_to_stop(
    key: &RunKey,
    journal: &Journal,
    process: u32,
) -> Result<Option<Driving>, Failure> {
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
        if let Ok(Some(ended)) = journal.drive() {
            return Ok(Some(ended));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    println!(
        "Run {key} was asked to stop; process {process} has not ended it yet. yw run status shows when it has."
    );
    Ok(None)
}

// Signal handlers only set atomics. Write the activity entry on the driver thread,
// including on early returns, and remove both registrations when the driver exits.
struct SignalLog<'a> {
    journal: &'a Journal,
    received: Arc<std::sync::atomic::AtomicUsize>,
    registrations: Vec<signal_hook::SigId>,
}

impl Drop for SignalLog<'_> {
    fn drop(&mut self) {
        use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
        for id in self.registrations.drain(..) {
            signal_hook::low_level::unregister(id);
        }
        let name = match i32::try_from(self.received.load(Ordering::SeqCst)) {
            Ok(SIGTERM) => "SIGTERM",
            Ok(SIGINT) => "SIGINT",
            Ok(SIGHUP) => "SIGHUP",
            _ => return,
        };
        self.journal.note(&format!("stop_signal {name}"));
    }
}

fn stop_on_signals(journal: &Journal) -> (Arc<AtomicBool>, SignalLog<'_>) {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    use signal_hook::flag;
    let stop = Arc::new(AtomicBool::new(false));
    let mut log = SignalLog {
        journal,
        received: Arc::default(),
        registrations: Vec::new(),
    };
    for signal in [SIGTERM, SIGINT, SIGHUP] {
        let value = usize::try_from(signal).unwrap_or_default();
        for registration in [
            flag::register(signal, Arc::clone(&stop)),
            flag::register_usize(signal, Arc::clone(&log.received), value),
        ] {
            match registration {
                Ok(id) => log.registrations.push(id),
                Err(error) => {
                    tracing::debug!(error = %error, "could not register run signal handler")
                }
            }
        }
    }
    (stop, log)
}

fn checkout_forge(trees: &Trees, settings: &RunSettings) -> Result<GhForge, Failure> {
    GhForge::for_base(Path::new(GH), trees, &settings.base)
        .map_err(|error| Failure::config("forge_target", sentence(&error.to_string())))
}

fn checked_work_forge(
    trees: &Trees,
    settings: &RunSettings,
    record: &Record,
) -> Result<GhForge, Failure> {
    let key = record.progress.run.key();
    let saved = record.destination.as_ref().ok_or_else(|| {
        Failure::refused(
            "run_destination_missing",
            format!(
                "Run {key} has no recorded publication destination. Save any changes in a still-preparing worktree before stopping this run. Then start a new run."
            ),
        )
    })?;
    let forge = checkout_forge(trees, settings)?;
    let (repository, base) = forge.target().map_err(publication::forge_failure)?;
    if !saved.matches(repository, base) {
        return Err(changed_destination(key));
    }
    Ok(forge)
}

fn changed_destination(key: &RunKey) -> Failure {
    Failure::refused(
        "run_destination_changed",
        format!(
            "Run {key}'s publication destination changed. Restore its original repository and base to resume."
        ),
    )
}

/// Does the locked run's work from its state on and tells the server how it ended. Work that the
/// forge's checks send back is done as any other round, on the same pull request.
async fn drive(
    connection: &Connection,
    journal: &Journal,
    mut record: Record,
    settings: &RunSettings,
    mut programs: Option<Programs<'_>>,
    ctx: &Context,
    stop: Arc<AtomicBool>,
) -> Result<(), Failure> {
    // One signal for every round: a stop between two of them ends the run too.
    loop {
        let work = programs.take();
        let driven = drive_once(connection, journal, record, settings, work, &stop, ctx).await?;
        let Driven::SentBack(sent_back) = driven else {
            return Ok(());
        };
        record = *sent_back;
        let selected = self::programs(settings, ctx)?;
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
    stop: &Arc<AtomicBool>,
    ctx: &Context,
) -> Result<Driven, Failure> {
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
            let step = if stop.load(Ordering::Relaxed) {
                Step::Stopped
            } else {
                prepare(connection, &trees, journal, &mut record, settings, ctx).await?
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
        .with_isolations(&programs.isolations);
        let checker = Checker::new(
            Environment::new(&own, &settings.variables),
            Agents::GRACE,
            Arc::clone(stop),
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
            stop,
        };
        let (title, text) = (record.title.clone(), record.text.clone());
        let item = ItemBrief {
            id: record.item(),
            title: &title,
            text: &text,
        };
        // The rounds wait on processes for as long as the run's time; nothing else runs meanwhile.
        while record.progress.run.goes_on() {
            let progress = record.progress.clone();
            record.progress = rounds
                .work_for_publication(
                    &item,
                    progress,
                    if settings.refs { &issues } else { &[] },
                    &mut |progress, stage| {
                        let changed_state = record.progress.run.state() != progress.run.state()
                            || record.progress.run.held_up() != progress.run.held_up();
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
        let forge = GhForge::for_base(Path::new(GH), &trees, &settings.base)
            .map_err(publication::forge_failure)?
            .with_budget(deadline, Arc::clone(stop));
        let checkout = record.checkout.clone();
        let pinned = record.policy.clone();
        let policy_check = || {
            let pinned = pinned
                .as_ref()
                .ok_or_else(|| "the recorded publication policy is missing".to_owned())?;
            verify_active_policy(&checkout, pinned, ctx)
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
    let left = leave_standing(connection, &trees, journal, &mut record, ctx).await?;
    if record.publication.is_some() {
        let forge =
            GhForge::new(Path::new(GH), &record.checkout).with_budget(deadline, Arc::clone(stop));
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
                    fixable: !keep_worktree(&record.progress.run)
                        && if pooled(&record) {
                            watch.is_some()
                        } else {
                            let place = record.progress.run.workplace();
                            place.is_some_and(|place| place.tree.exists())
                        },
                };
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
    }
    println!("{}", line(&record));
    if let State::WaitingForAnswer(questions) = record.progress.run.state() {
        print!("{}", numbered(questions));
        println!("{}", how_to_answer(&key));
    }
    if record.progress.run.held_up().is_some() {
        println!("Settle what held it up, then go on by yw run resume {key}.");
    }
    Ok(Driven::Over)
}

/// Whether work on the run's open pull request ended before it was published.
fn ended_on_standing(record: &Record) -> bool {
    record.standing.is_some()
        && record.publication.is_none()
        && matches!(record.progress.run.state(), State::WaitingForPerson(_))
}

/// Leaves the pull request as it was last published when work on it ended, that work kept on the
/// run's local branch; whether there was any.
async fn leave_standing(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
    ctx: &Context,
) -> Result<bool, Failure> {
    if !ended_on_standing(record) {
        return Ok(false);
    }
    rescue_work(connection, trees, journal, record, ctx).await?;
    lift_question(connection, journal, record, "ended").await?;
    record.publication = record.standing.take();
    record.pending = None;
    checkpoint(journal, record)?;
    Ok(true)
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
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let _driving = lock_run(&journal, key)?;
    let record = read(&journal, key)?;
    let (stop, _signals) = stop_on_signals(&journal);
    answer_record(&connection, &journal, record, answer, ctx, stop).await
}

async fn answer_record(
    connection: &Connection,
    journal: &Journal,
    mut record: Record,
    answer: String,
    ctx: &Context,
    stop: Arc<AtomicBool>,
) -> Result<(), Failure> {
    let key = record.progress.run.key().clone();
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
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let dirs = checkout_of(&record)?;
    let settings = saved_settings(&mut record, &dirs)?;
    let reached = record.progress.run.limit_before_agent();
    let programs = reached
        .is_none()
        .then(|| programs(&settings, ctx))
        .transpose()?;
    pin_policy(journal, &mut record, &settings, programs.as_ref())?;
    if let Some(limit) = reached {
        record.remote_answer = None;
        record.progress.run = settle(&record.progress.run, limit_reached(limit));
        record.told = false;
        checkpoint(journal, &record)?;
        return drive(connection, journal, record, &settings, None, ctx, stop).await;
    }
    let trees = Trees::new(&record.checkout, &runs_root(&record.checkout));
    checked_work_forge(&trees, &settings, &record)?;
    confirm_slot(connection, ctx, &record).await?;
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
    lift_question(connection, journal, &mut record, "was answered").await?;
    let session = begin_claim(connection, journal, &mut record).await?;
    let step = match claim(connection, &record, session).await {
        Ok(claimed) => {
            remember_claim(connection, &mut record, claimed).await?;
            Step::Answered(answer)
        }
        // The server gave no decision. The run goes on waiting, so the same answer can be given
        // again once the server is back, and a watcher gives the one it saved.
        Err(failure) if failure.kind == Kind::Unreachable => return Err(failure),
        Err(failure) => {
            tracing::debug!(code = failure.code, "the item could not be claimed again");
            broken("the item could not be claimed again".to_owned())
        }
    };
    record.remote_answer = None;
    record.progress.run = settle(&record.progress.run, step);
    record.told = false;
    checkpoint(journal, &record)?;
    drive(connection, journal, record, &settings, programs, ctx, stop).await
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
            &run.item().to_string(),
            "work",
        )
        .and_then(|branch| match &record.lease {
            Some(lease) => trees.use_prepared(&lease.path, &branch, &settings.base),
            None => trees.reserve(run.key(), &branch, &settings.base),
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
        if let Err(error) = trees.materialize(&place) {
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
    if let Err(refusal) = check_push(&push, to, ctx).await {
        tracing::debug!(code = refusal.code, "the branch cannot be pushed");
        return Ok(broken("its branch cannot be pushed".to_owned()));
    }
    let session = begin_claim(connection, journal, record).await?;
    let step = match claim_on(connection, record, &place.branch, session).await {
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

/// Saves the session before a request can open a claim whose response might be lost.
async fn begin_claim(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
) -> Result<SessionId, Failure> {
    let session = match record.claim_session {
        Some(session) => session,
        None => {
            connection
                .register("cli", record.progress.run.key().as_str(), false)
                .await?
                .session_id
        }
    };
    record.claim_session = Some(session);
    record.claim_in_flight = true;
    checkpoint(journal, record)?;
    Ok(session)
}

/// Claims the item of a run that was held up again: nothing renewed the claim while the run waited
/// for the person, and no pull request is opened under a stale one.
async fn claim_held_up(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    ctx: &Context,
) -> Result<(), Failure> {
    if record.progress.run.held_up().is_none() {
        return Ok(());
    }
    confirm_slot(connection, ctx, record).await?;
    publication::verify_waiting_claims(connection, record).await?;
    let session = begin_claim(connection, journal, record).await?;
    let claimed = claim(connection, record, session).await?;
    remember_claim(connection, record, claimed).await?;
    checkpoint(journal, record)
}

/// Claims the run's item, or claims it again, with its areas and the branch of its tree.
async fn claim(
    connection: &Connection,
    record: &Record,
    session: SessionId,
) -> Result<Claimed, Failure> {
    let Some(place) = record.progress.run.workplace() else {
        return Err(Failure::config(
            "no_workplace",
            "the run has no tree to claim the item for",
        ));
    };
    claim_on(connection, record, &place.branch, session).await
}

/// Claims the run's item with its areas and `branch`.
async fn claim_on(
    connection: &Connection,
    record: &Record,
    branch: &BranchName,
    session: SessionId,
) -> Result<Claimed, Failure> {
    let named = NamedBranch::parse(branch.as_str())
        .map_err(|error| Failure::config("invalid_branch", error.to_string()))?;
    let branches = branch::branches(&[named], connection, &connection.me)?;
    let request = ClaimRequest {
        session_id: session,
        areas: record.areas.clone(),
        wide: None,
        kind: None,
        branches,
    };
    if pooled(record) {
        connection
            .client
            .claim_for_run(record.item(), &request, record.progress.run.key().as_str())
            .await
    } else {
        connection.client.claim(record.item(), &request).await
    }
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
    record.claim_in_flight = false;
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
    connection
        .client
        .note_run_turn(item, key.as_str(), turn, RunNoteKind::Question, &note)
        .await
        .map_err(|error| connection.failed(error))?;
    let result = connection
        .client
        .hold_run_question(item, key.as_str(), turn)
        .await
        .map_err(|error| connection.failed(error))?;
    let HoldRecorded::Hold { hold, .. } = result else {
        return Err(question_unconfirmed());
    };
    record.hold = Some(hold.id);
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
        record.hold = connection
            .client
            .find_run_question_hold(item, run.key().as_str(), run.asked())
            .await
            .map_err(|error| connection.failed(error))?;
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
    ctx: &Context,
) -> Result<(), Failure> {
    match record.progress.run.state().clone() {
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
            Ok(())
        }
        State::WaitingForPerson(pull_request) => {
            if leave_standing(connection, trees, journal, record, ctx).await?
                || record.publication.is_some()
            {
                return release_tree(connection, trees, journal, record, ctx).await;
            }
            reconcile_review(connection, journal, record, &pull_request).await
        }
        State::Failed(_) | State::Stopped => {
            tell_end(connection, trees, journal, record, ctx).await
        }
        _ => Ok(()),
    }
}

/// Commits what an ended run left uncommitted in its tree, unless the tree itself is kept.
async fn rescue_work(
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
            && !trees.is_at(&place.tree, &place.base).unwrap_or_default()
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

async fn tell_end(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
    ctx: &Context,
) -> Result<(), Failure> {
    rescue_work(connection, trees, journal, record, ctx).await?;
    // A crash can land after the server granted the hold but before we saved its receipt.
    if pooled(record)
        && record.lease.is_none()
        && record.progress.run.workplace().is_none()
        && let Some(session) = record.claim_session
    {
        Lease::release_unrecorded(
            connection,
            ctx,
            &record.checkout,
            session,
            record.item(),
            record.progress.run.key(),
        )
        .await?;
    }
    if !record.told {
        lift_question(connection, journal, record, "ended").await?;
        release_primary(connection, record).await?;
        record.claim_in_flight = false;
        record.told = true;
        checkpoint(journal, record)?;
    }
    release_tree(connection, trees, journal, record, ctx).await
}

fn rescue_issues(record: &Record) -> Vec<u64> {
    if let Some(destination) = &record.destination {
        return publication::issue_numbers(record, false, &destination.repository)
            .unwrap_or_default();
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
        return publication::issue_numbers(record, false, issue.repo_path()).unwrap_or_default();
    }
    Vec::new()
}

async fn can_rescue_ending_tree(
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

async fn release_primary(connection: &Connection, record: &Record) -> Result<(), Failure> {
    let item = record.item();
    if let Some(owner) = &record.primary_ownership {
        match connection.client.release_owned(item, owner).await {
            Ok(_) => return Ok(()),
            Err(error) if error.code() == "no_claim" => {}
            Err(error) => return Err(connection.failed(error)),
        }
    }
    // The server checks acquisition history before releasing a claim using its session alone.
    if let Some(session) = record.claim_session
        && (record.claim_in_flight || record.primary_ownership.is_none())
        && let Err(error) = connection.client.release_acquired(item, session).await
        && error.code() != "no_claim"
    {
        return Err(connection.failed(error));
    }
    Ok(())
}

fn pooled(record: &Record) -> bool {
    record
        .policy
        .as_ref()
        .is_some_and(|policy| policy.settings.worktree == WorktreeMode::Pool)
}

fn missing_lease() -> Failure {
    Failure::refused(
        "run_lease_missing",
        "The original pool hold cannot be verified. No worktree was changed. Check yw worktree list.",
    )
}

async fn take_slot(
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
            lease.release(connection, ctx).await?;
        }
        return Err(error);
    }
    Ok(())
}

async fn confirm_slot(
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

fn owned_tree(record: &Record, path: &Path, ctx: &Context) -> Result<(), Failure> {
    if !pooled(record) && record.lease.is_none() {
        return standalone_tree(record, path);
    }
    let lease = record.lease.as_ref().ok_or_else(missing_lease)?;
    if !pooled(record) || lease.path != path || Some(lease.session) != record.claim_session {
        return Err(missing_lease());
    }
    lease.check_local(&record.checkout, ctx)
}

async fn release_tree(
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
        return remove_tree(trees, journal, record);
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
    let released = lease.release(connection, ctx).await;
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

fn remove_tree(trees: &Trees, journal: &Journal, record: &mut Record) -> Result<(), Failure> {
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
    if pooled(record) {
        return Err(missing_lease());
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

fn keep_worktree(run: &Run) -> bool {
    run.tree_changed()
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

fn checkout_of(record: &Record) -> Result<GitDirs, Failure> {
    GitDirs::at(&record.checkout).ok_or_else(|| {
        Failure::config(
            "no_checkout",
            format!(
                "The checkout of run {}, {}, is gone.",
                record.progress.run.key(),
                record.checkout.display()
            ),
        )
    })
}

fn require_recorded_worktree(record: &Record) -> Result<(), Failure> {
    if let Some(dirs) = GitDirs::at(&record.checkout)
        && let Ok(current) = settings(&dirs)
    {
        require_pool(&dirs, current.worktree)?;
        if (current.worktree == WorktreeMode::Pool) != pooled(record) {
            return Err(changed_policy(record.progress.run.key()));
        }
    }
    Ok(())
}

/// Has the run wait for the forge's checks as `current` says: that is no part of what its work is
/// checked by. A run whose project no longer waits for them is left to the person.
fn wait_as_now(record: &mut Record, current: &RunSettings) {
    if let Some(policy) = &mut record.policy {
        policy.settings.ci.clone_from(&current.ci);
    }
    if current.ci.is_none() && matches!(record.progress.run.state(), State::WaitingForCi(_)) {
        record.progress.run = settle(&record.progress.run, Step::Unanswered);
    }
}

fn saved_settings(record: &mut Record, dirs: &GitDirs) -> Result<RunSettings, Failure> {
    let mut current = usable_settings(dirs)?;
    require_pool(dirs, current.worktree)?;
    wait_as_now(record, &current);
    if let Some(policy) = &record.policy {
        keep_allowances(&mut current, &policy.settings);
    }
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

/// Gives work already underway the allowances with which it started. They bound the work and judge nothing, so
/// they can change for another run while this one works.
fn keep_allowances(current: &mut RunSettings, started: &RunSettings) {
    current.limits = started.limits;
    current.implementer_profile.timeout = started.implementer_profile.timeout;
    current.reviewer_profile.timeout = started.reviewer_profile.timeout;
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
    keep_allowances(&mut current, &pinned.settings);
    // How a run waits for the forge's checks can change for another run while this one works.
    current.ci.clone_from(&pinned.settings.ci);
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
    ci: Option<ci::Followed<'a>>,
    stages: &'a [StageMetric],
}

fn summary(record: &Record) -> Summary<'_> {
    let run = &record.progress.run;
    let spent = run.spent();
    let state = run.state().name();
    let pending = record
        .status_read_failure
        .or_else(|| record.pending.as_ref().map(PublicationPending::notice));
    let reason = match run.failure() {
        Some(failure) => Reason::Failure(StageResult::failure(failure)),
        None if run.held_up().is_some() => Reason::Failure(StageResult::HeldUp),
        None if pending.is_some() => Reason::State("publication_pending"),
        None => Reason::State(state),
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
        } else if keep_worktree(run) {
            "retained"
        } else {
            "none_pending"
        },
        publication_http_status: pending.and_then(|notice| notice.http_status),
        publication_retry_after_seconds: pending.and_then(|notice| notice.retry_after_seconds),
        publication_pending_detail: pending,
        ci: ci::state(record),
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
                PendingCode::MergeReportPending => {
                    " (settlement pending, waiting for the project tracker or an authorized merge report)"
                }
                PendingCode::SettlementIncomplete => " (settlement pending, the claim could not be settled)",
                PendingCode::LegacyEvidenceMissing => {
                    " (settlement needs the original claim and checked commit evidence; review the pull request and work item manually)"
                }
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
        State::WaitingForCi(pull_request) => {
            format!("waits for the checks on {pull_request}")
        }
        State::WaitingForPerson(pull_request) => format!(
            "waits for you on {pull_request}{}{}{}",
            ci::describe(record),
            if record.text_of.is_empty() {
                ""
            } else {
                "; its text still tells of an earlier commit, resume to retry"
            },
            record
                .progress
                .run
                .unfinished()
                .map_or_else(String::new, |why| format!(
                    "; its work {}",
                    unfinished(why, record)
                )),
        ),
        State::WaitingForAnswer(questions) => match questions.all().len() {
            1 => "waits for your answer to its question".to_owned(),
            many => format!("waits for your answer to its {many} questions"),
        },
        State::Merged(pull_request) => format!("merged as {pull_request}"),
        State::Rejected(pull_request) => format!("{pull_request} was closed without a merge"),
        State::Failed(failure) => failed(failure, record.safe_diagnostics),
        other => {
            let state = other.name().replace('_', " ");
            match record.progress.run.held_up() {
                Some(why) if record.safe_diagnostics => format!("{state}, held up: {why}"),
                Some(_) => format!("{state}, held up: see its private records"),
                None => state,
            }
        }
    }
}

/// Why work ended, as a person reads it. Free text can hold what a program printed, so it is
/// shown only where the journal is known to keep that out.
fn failed(failure: &RunFailure, safe: bool) -> String {
    let why = match failure {
        RunFailure::Limit(Limit::Time) => "its time was up",
        RunFailure::Limit(Limit::RoleTime) => "its agent exceeded the role timeout",
        RunFailure::Limit(Limit::Budget) => "its budget was spent",
        RunFailure::Limit(Limit::Tokens) => "its token budget was spent",
        RunFailure::Limit(Limit::UnknownTokens) => "its token usage is unknown",
        RunFailure::NoRoundsLeft => "the work was still sent back when its fix rounds were spent",
        RunFailure::ReviewerChangedTheWork => "the reviewer changed the work",
        RunFailure::AgentFailed => {
            "the agent did not return a usable response; see its private records"
        }
        RunFailure::WorkChanged(why) if safe => {
            return format!("failed: {why}; the worktree was kept");
        }
        RunFailure::Broken(why) if safe => return format!("failed: {why}"),
        RunFailure::WorkChanged(_) => "the work changed; the worktree was kept",
        RunFailure::Broken(_) => "see its private records",
    };
    format!("failed: {why}")
}

fn unfinished(why: &Unfinished, record: &Record) -> String {
    match why {
        Unfinished::Stopped => "was stopped".to_owned(),
        Unfinished::Failed(failure) => failed(failure, record.safe_diagnostics),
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

#[cfg(test)]
mod initial_journal {
    use super::*;

    /// A run as it starts, with nothing done yet.
    pub(super) fn initial() -> InitialRun {
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let settings = RunSettings::parse(
            "[run]\nbase='origin/release'\n[[run.checks]]\nname='build'\ncommand='true'",
        )
        .unwrap();
        InitialRun {
            title: "Adjust totals".into(),
            text: String::new(),
            checkout: PathBuf::from("widgets"),
            areas: Vec::new(),
            run: Run::new(key, yw_domain::ids::ItemId(1), settings.limits),
            policy: Policy {
                settings,
                implementer: "worker".into(),
                reviewer: "reviewer".into(),
                isolations: Default::default(),
            },
            related: Vec::new(),
            destination: Destination::new("acme/api", "release"),
        }
    }

    #[test]
    fn the_first_write_includes_the_destination_even_if_startup_ends_there() {
        let mut first = Vec::new();
        let result = initial().persist(|record| {
            first = serde_json::to_vec(record).unwrap();
            Err(std::io::ErrorKind::Interrupted.into())
        });
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::Interrupted);
        let saved: Record = serde_json::from_slice(&first).unwrap();
        assert_eq!(
            saved.destination,
            Some(Destination::new("acme/api", "release"))
        );
        assert!(saved.stages.is_empty());
        assert!(saved.primary.is_none());
    }
}
