//! Starting a run, taking it up again and driving its work.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rand::RngExt as _;

use yw_client::api::{ClaimOutcome, ItemFile};
use yw_client::git_dirs::GitDirs;
use yw_client::private_file::Principal;
use yw_domain::item::ItemKey;
use yw_domain::radar::BranchName;
use yw_domain::run::agents::ProfileName;
use yw_run::{Failure as RunFailure, ItemBrief, Limit, Run, RunKey, Spent, State, Step};
use yw_run_local::{
    Agents, Checker, Environment, GhForge, Programs, Progress, Publisher, Rounds, RunSettings,
    Stage, StageEvent, StageMetric, StageResult, Trees, WorktreeMode, branch_for,
};

use super::agents::{Proofs, programs, run_variable};
use super::diagnostics::{chosen, require_pool, usable_file};
use super::item_files;
use super::journal::Journal;
use super::journal::record::{
    Destination, LinkedClaim, PendingCode, PendingNotice, Policy, PublicationPending, Record,
};
use super::lease::{Lease, UNHEARD_LIMIT};
use super::order::{Carrying, Refusal, may_begin, places};
use super::report::ReportedWork;
use super::wording::why;
use super::words::SaidOnServer;
use crate::commands::check::push::{PushedTo, check_push};
use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};

/// The program a run reaches GitHub through, as the person signed in to it.
const GH: &str = "gh";

#[path = "account.rs"]
mod account;
#[path = "ci.rs"]
mod ci;
#[path = "claims.rs"]
mod claims;
#[path = "destination.rs"]
mod destination;
#[path = "found.rs"]
mod found;
#[path = "handoff.rs"]
mod handoff;
#[path = "legacy_review.rs"]
mod legacy_review;
#[path = "opened.rs"]
pub(super) mod opened;
#[path = "ordered.rs"]
mod ordered;
#[path = "policy.rs"]
mod policy;
#[path = "printed.rs"]
pub(super) mod printed;
#[path = "publication.rs"]
mod publication;
#[path = "questions.rs"]
mod questions;
#[path = "rescue.rs"]
mod rescue;
#[path = "reviewed.rs"]
mod reviewed;
#[path = "status.rs"]
mod status;
#[path = "stop.rs"]
mod stop;
#[path = "taken_up.rs"]
mod taken_up;
#[path = "telling.rs"]
mod telling;
#[path = "tree.rs"]
mod tree;
#[path = "watch.rs"]
mod watch;
use claims::{
    begin_claim, claim_held_up, claim_on, held_already, release_primary, remember_claim, unclaimed,
};
use destination::{changed_destination, checked_work_forge, destination};
pub(super) use ordered::{go_on_as_ordered, stop_as_ordered};
use policy::{
    check_recorded_worktree, check_selected_isolations, is_base_chosen, pin_policy, policy,
    require_recorded_worktree, saved_settings, verify_active_policy, wait_as_now,
};
pub(super) use questions::answer;
use questions::{ask, how_to_answer, lift_question};
use rescue::rescue_work;
use reviewed::reconcile_review;
pub(super) use status::status;
pub(super) use stop::stop;
use stop::stop_on_signals;
pub(super) use telling::describe;
use telling::line;
use tree::{
    confirm_slot, keep_worktree, owned_tree, pooled, release_tree, standalone_tree, take_slot,
};
pub(super) use watch::{Patience, watch};

/// Who had a run worked on, as far as its work heeds them.
struct Caller<'a> {
    /// Set when somebody asks for the work to stop.
    stop: Arc<AtomicBool>,
    /// The order the work carries out, when it does.
    order: Option<&'a Carrying>,
}

impl Caller<'_> {
    /// Says that the run is at its work, to whoever ordered that.
    fn begun(&self) {
        if let Some(order) = self.order {
            order.begun();
        }
    }

    /// Says that what was asked for is not done, whatever else the process goes on with.
    fn refused(&self, failure: &Failure, ctx: &Context) {
        if let Some(order) = self.order {
            order.refused(Refusal::of(failure, &places(ctx)));
        }
    }
}

/// The checkout around the directory a command runs in, by its git directories and its main work
/// tree.
fn checkout_here(ctx: &Context) -> Result<(GitDirs, PathBuf), Failure> {
    let dirs = GitDirs::around(&ctx.cwd).ok_or_else(|| {
        Failure::config(
            "no_checkout",
            "Run yw run in a checkout of the repository the item is about.",
        )
    })?;
    let checkout = dirs
        .main_work_tree()
        .unwrap_or_else(|| dirs.work_tree().to_path_buf());
    Ok((dirs, checkout))
}

/// What a run of a checkout works with, checked before anything is asked of the server.
struct Means {
    checkout: PathBuf,
    settings: RunSettings,
    programs: Programs<'static>,
    destination: Destination,
}

impl Means {
    /// What a run started here works with: from the branch `base` when one is given, else from the
    /// one the settings name, and with the agents of `profile` when one is named.
    fn here(
        ctx: &Context,
        base: Option<&BranchName>,
        profile: Option<&ProfileName>,
    ) -> Result<Self, Failure> {
        let (dirs, checkout) = checkout_here(ctx)?;
        let mut settings = chosen(usable_file(&dirs)?, profile)?;
        require_pool(&dirs, settings.worktree)?;
        let programs = programs(&settings, ctx)?;
        let trees = Trees::new(&checkout, &runs_root(&checkout));
        if let Some(base) = base {
            settings.base = trees.beside(&settings.base, base).map_err(|error| {
                Failure::config("unreadable_remotes", sentence(&error.to_string()))
                    .telling(sentence(error.diagnostic()))
            })?;
        }
        let destination = destination(&trees, &settings)?;
        Ok(Self {
            checkout,
            settings,
            programs,
            destination,
        })
    }
}

/// Makes the checks of [`start`] that need no item, and answers the checkout a run would work from:
/// with the agents a run usually has, or those of any profile.
///
/// # Errors
/// The [`Failure`] a run that names no profile would end with, when none can start here.
pub(super) fn ready(ctx: &Context) -> Result<PathBuf, Failure> {
    let (dirs, checkout) = checkout_here(ctx)?;
    let file = usable_file(&dirs)?;
    require_pool(&dirs, file.settings.worktree)?;
    let mut proofs = Proofs::default();
    if let Err(usual) = proofs.usable(&file.settings, ctx) {
        let mut others = file.profiles().filter_map(|name| file.with(name));
        if !others.any(|settings| proofs.usable(&settings, ctx).is_ok()) {
            return Err(usual.into());
        }
    }
    let trees = Trees::new(&checkout, &runs_root(&checkout));
    destination(&trees, &file.settings)?;
    Ok(checkout)
}

/// A run to start.
pub struct Start {
    /// The item.
    pub key: ItemKey,
    /// The areas its claim declares beside the item's own.
    pub areas: Vec<String>,
    /// The other items its pull request delivers.
    pub related: Vec<ItemKey>,
    /// The branch it works from; `None` for the one the settings name.
    pub base: Option<BranchName>,
    /// The profile whose agents do the work; `None` for those the settings name for every run.
    pub profile: Option<ProfileName>,
    /// Whether it goes on by itself once a question of its agent is answered.
    pub wait_for_answers: bool,
}

/// Starts a run. One that an `order` asks for takes the order's key and begins only on an item that
/// says what it said to whoever asked, that nobody holds and that no run of this machine is at; when
/// it cannot begin, it is over.
///
/// # Errors
/// A [`Failure`] when the run cannot start; one that started ends in its journal instead.
pub async fn start(start: Start, order: Option<&Carrying>, ctx: &Context) -> Result<(), Failure> {
    let Start {
        key,
        areas,
        related,
        base,
        profile,
        wait_for_answers,
    } = start;
    let Means {
        checkout,
        settings,
        programs,
        destination,
    } = Means::here(ctx, base.as_ref(), profile.as_ref())?;
    let connection = ctx.connect().await?;
    if wait_for_answers {
        watch::supported(&connection).await?;
    }
    let item = connection.resolve(&key).await?;
    let detail = connection
        .client
        .item(item)
        .await
        .map_err(|error| connection.failed(error))?;
    if let Some(order) = order {
        order.unchanged(detail.digest.as_ref())?;
    }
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
    let listed = item_files::listed(&connection, item).await?;
    if let (Some(order), Some(digest)) = (order, &listed.digest) {
        order.unchanged(Some(digest))?;
    }
    let key = match order {
        Some(order) => {
            let runs = Journal::all(connection.state.runs(), &principal(ctx));
            let runs: Vec<Run> = runs
                .iter()
                .filter_map(|journal| Some(journal.read().ok()?.progress.run))
                .collect();
            may_begin(&runs, order.run(), item)?;
            order.run().clone()
        }
        None => new_key()?,
    };
    let initial = InitialRun {
        files: listed.files,
        title: detail.item.title.to_string(),
        text: detail
            .context
            .as_ref()
            .map(|context| context.summary.clone())
            .unwrap_or_default(),
        checkout,
        areas: declared.into_iter().collect(),
        run: Run::new(key.clone(), item, settings.limits),
        policy: policy(&settings, &programs, base.is_some()),
        related: linked,
        destination,
    };
    let journal = Journal::of(connection.state.runs(), &key, principal(ctx));
    let driving = lock_run(&connection, &journal, &key).await?;
    let record = initial
        .persist(|record| journal.write(record))
        .map_err(|error| unwritable(&key, &error))?;
    let agents = profile.map_or_else(String::new, |name| format!(" with the profile {name}"));
    journal.note(&format!("started for #{item}{agents}"));
    println!("Run {key} of #{item} started; yw run log {key} shows what it does.");
    let (stop, _signals) = stop_on_signals(&journal);
    let caller = Caller {
        stop: Arc::clone(&stop),
        order,
    };
    let driven = drive(
        &connection,
        &journal,
        record,
        &settings,
        Some(programs),
        ctx,
        &caller,
    )
    .await;
    if let Some(order) = order.filter(|order| !order.is_said()) {
        let failure = driven.as_ref().err();
        let ended = end_unbegun(&connection, &journal, failure, order, ctx).await;
        return driven.and(ended);
    }
    driven?;
    drop(driving);
    if wait_for_answers {
        let connection = connection.forgetful();
        watch::wait(&key, &connection, &journal, ctx, stop, true).await?;
    }
    Ok(())
}

/// The key of a run that begins.
///
/// # Errors
/// A [`Failure`] when the key made has no form a run's key may have.
pub(super) fn new_key() -> Result<RunKey, Failure> {
    let key = format!("r-{:012x}", rand::rng().random::<u64>() & 0xffff_ffff_ffff);
    RunKey::parse(&key).map_err(|error| Failure::config("no_run_key", sentence(&error.to_string())))
}

/// Says why an ordered run did not begin. One that `failure` left as it was is ended, as it would
/// otherwise stand in the way of the next one asked for.
async fn end_unbegun(
    connection: &Connection,
    journal: &Journal,
    failure: Option<&Failure>,
    order: &Carrying,
    ctx: &Context,
) -> Result<(), Failure> {
    let failure = failure.map(|failure| Refusal::of(failure, &places(ctx)));
    let mut record = journal
        .read()
        .map_err(|error| unwritable(order.run(), &error))?;
    // Read before the run is ended: what held it up is not told any more after that.
    let noted = order
        .why()
        .or(failure)
        .or_else(|| why(&record).map(|why| sentence(&why).into()));
    let ended = if record.progress.run.state().is_open() {
        let why = noted.as_ref().map_or_else(
            || "it ended before it began".to_owned(),
            |refusal| refusal.why.clone(),
        );
        end_here(connection, journal, &mut record, broken(why), ctx).await
    } else {
        Ok(())
    };
    order.refused(noted.unwrap_or_else(|| "The run was stopped before it began.".into()));
    ended
}

/// Ends an open run that no process is at by `step`, and lets go of what it holds.
async fn end_here(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    step: Step,
    ctx: &Context,
) -> Result<(), Failure> {
    record.interrupt_stage();
    if record.progress.run.state().is_open() {
        record.progress.run = settle(&record.progress.run, step);
        record.told = false;
        checkpoint(journal, record)?;
    }
    let trees = Trees::new(&record.checkout, &runs_root(&record.checkout));
    tell(connection, &trees, journal, record, ctx).await?;
    item_files::clear(journal, record);
    checkpoint(journal, record)
}

// A new run always has a destination. Only a journal from an older client can lack one.
struct InitialRun {
    title: String,
    text: String,
    files: Vec<ItemFile>,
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
            files: self.files,
            checkout: self.checkout,
            areas: self.areas,
            progress: Progress {
                run: self.run,
                session: None,
                title: String::new(),
                summary: String::new(),
                assumptions: Vec::new(),
                reply: String::new(),
                why: String::new(),
                changes: Vec::new(),
                by_template: None,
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
            shown: None,
            kept: None,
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

/// What a run goes on for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aim {
    /// The work it stopped at, or what its person said since.
    GoOn,
    /// What its base got since the work began, brought into its branch.
    BringInBase,
}

/// Goes on with the run `key` where it stopped, for this `aim`, as somebody typed or as an `order`
/// asks.
///
/// # Errors
/// A [`Failure`] when there is no such run, or it cannot go on.
pub async fn resume(
    key: &RunKey,
    aim: Aim,
    order: Option<&Carrying>,
    ctx: &Context,
) -> Result<(), Failure> {
    check_recorded_worktree(key, ctx)?;
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let _driving = lock_run(&connection, &journal, key).await?;
    let mut record = read(&journal, key)?;
    item_files::clear(&journal, &record);
    require_recorded_worktree(&record)?;
    if aim == Aim::BringInBase
        && (record.publication.is_none()
            || !matches!(record.progress.run.state(), State::WaitingForPerson(_)))
    {
        return Err(Failure::refused(
            "run_has_its_branch",
            format!(
                "Run {key} is {}. The base is brought into its branch only while its pull request waits for you.",
                record.progress.run.state().name()
            ),
        ));
    }
    if record.publication.is_some() {
        if handoff::clear_handoff_pending(&mut record) {
            checkpoint(&journal, &record)?;
        }
        if !matches!(
            record.progress.run.state(),
            State::Merged(_) | State::Rejected(_)
        ) {
            let current = usable_file(&checkout_of(&record)?)?.settings;
            wait_as_now(&mut record, &current);
            checkpoint(&journal, &record)?;
        }
        let (stop, _signals) = stop_on_signals(&journal);
        let caller = Caller { stop, order };
        let taken =
            taken_up::take_up(&connection, &journal, &mut record, aim, &caller.stop, ctx).await;
        // What the run cannot work on keeps it from nothing else it still owes the pull request.
        let refused = match taken {
            Ok(Some((settings, programs))) => {
                let work = Some(programs);
                return drive(&connection, &journal, record, &settings, work, ctx, &caller).await;
            }
            Ok(None) => None,
            Err(failure) => {
                caller.refused(&failure, ctx);
                Some(failure)
            }
        };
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
            && !handoff::label_pending(&record)
            && record.text_of.is_empty()
            && !ci::due(&record)
            && (matches!(
                record.progress.run.state(),
                State::Merged(_) | State::Rejected(_)
            ) || handoff::handoffs_complete(&record))
        {
            if let Some(refused) = refused {
                return Err(refused);
            }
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
        drive(&connection, &journal, record, &settings, None, ctx, &caller).await?;
        return refused.map_or(Ok(()), Err);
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
    let caller = Caller { stop, order };
    drive(
        &connection,
        &journal,
        record,
        &settings,
        programs,
        ctx,
        &caller,
    )
    .await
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
        let issues = match account::issues_for_run(&record, settings, &forge) {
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
        let policy_check = || verify_active_policy(&checkout, &pinned, ctx);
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
        caller.begun();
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
    }
    item_files::clear(journal, &record);
    println!("{}", line(&record));
    if let State::WaitingForAnswer(questions) = record.progress.run.state() {
        print!("{questions}");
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

/// The run's tree, a branch the member may push, and its claim; the step that says how that went.
async fn prepare(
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
            taken_up::leave_standing(connection, trees, journal, record, ctx).await?;
            if record.publication.is_some() {
                return release_tree(connection, trees, journal, record, ctx).await;
            }
            reconcile_review(connection, journal, record, &pull_request).await
        }
        State::Failed(_) | State::Stopped => {
            tell_end(connection, trees, journal, record, ctx).await
        }
        State::Preparing
        | State::Implementing(_)
        | State::Checking
        | State::Reviewing
        | State::Publishing
        | State::Rechecking
        | State::WaitingForCi(_)
        | State::Merged(_)
        | State::Rejected(_) => Ok(()),
    }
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

async fn lock_run(
    connection: &Connection,
    journal: &Journal,
    key: &RunKey,
) -> Result<ReportedWork, Failure> {
    ReportedWork::take_in_turn(connection, journal)
        .await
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

/// Where the trees of a checkout's runs lie: beside it, as `<checkout>-runs`.
fn runs_root(checkout: &Path) -> PathBuf {
    let mut name = checkout
        .file_name()
        .map(std::ffi::OsStr::to_os_string)
        .unwrap_or_default();
    name.push("-runs");
    checkout.with_file_name(name)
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
#[path = "told_tests.rs"]
mod told_tests;

#[cfg(test)]
mod initial_journal {
    use super::*;
    use yw_run_local::RunFile;

    /// A run as it starts, with nothing done yet.
    pub(super) fn initial() -> InitialRun {
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let file = RunFile::parse(
            "[run]\nbase='origin/release'\n[[run.checks]]\nname='build'\ncommand='true'",
        );
        let settings = file.unwrap().settings;
        InitialRun {
            title: "Adjust totals".into(),
            text: String::new(),
            files: Vec::new(),
            checkout: PathBuf::from("widgets"),
            areas: Vec::new(),
            run: Run::new(key, yw_domain::ids::ItemId(1), settings.limits),
            policy: Policy {
                settings,
                base_chosen: false,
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
