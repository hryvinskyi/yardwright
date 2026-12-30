//! Starting a run of an item.

use std::collections::BTreeSet;
use std::sync::Arc;

use rand::RngExt as _;
use tokio::task::spawn_blocking;
use yw_client::git_dirs::GitDirs;
use yw_domain::item::ItemKey;
use yw_domain::radar::BranchName;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::pipeline::PipelineName;
use yw_domain::run::start_point::{Agreed, NewBranchName, OpensAs, PullWay, StartsFrom};
use yw_run::{Run, RunKey, State};
use yw_run_local::AgentEnvironments;

use super::super::item_files;
use super::super::journal::Journal;
use super::super::journal::envelope::{NewerRun, Unread};
use super::super::journal::record::{Beginning, LinkedClaim, PullThen, Record};
use super::super::order::{
    Carrying, Refusal, fit_together, may_begin, may_begin_beside, may_go_on_beside, may_go_on_in,
    places,
};
use super::super::settings::path_of_settings;
use super::super::setup::SettingsTurn;
use super::super::wording::why;
use super::caller::Caller;
use super::crew::{Crew, Team};
use super::drive::drive;
use super::means::{Followed, Means};
use super::passing::who_has;
use super::policy::{policy, verify_unchanged};
use super::refusals::unwritable;
use super::saved::{lock_run, principal, read};
use super::stepping::broken;
use super::stop::stop_on_signals;
use super::{end_here, watch};
use crate::commands::check::Governed;
use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};

#[path = "start/fork_code.rs"]
mod fork_code;
#[path = "start/from_pull.rs"]
pub(super) mod from_pull;
#[path = "start/from_run.rs"]
mod from_run;
#[path = "start/initial.rs"]
mod initial;
#[path = "start/offered.rs"]
mod offered;

pub(super) use fork_code::{ForkRuns, may_go_onto};
use fork_code::{agreed_to, in_the_base};
use from_pull::{Asks, There};
use initial::InitialRun;
#[cfg(test)]
pub(super) use initial::initial_journal;
pub(in crate::commands::run) use offered::offered_here;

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
    /// The open pull request it begins from; `None` for a run from its base.
    pub pull: Option<PullChoice>,
    /// The run of this machine whose work it begins from; `None` for a run from anywhere else.
    pub from: Option<RunKey>,
    /// Whether its person agrees that the code of a fork runs here, where that run worked with such code or the
    /// base has it. What they agree to for a pull request comes with that.
    pub fork_code: bool,
    /// The name of its branch; `None` for the name yw gives.
    pub branch: Option<NewBranchName>,
    /// How it opens its pull request; `None` for the way the settings say.
    pub opens: Option<OpensAs>,
    /// The profile whose agents do the work; `None` for those the settings name for every run.
    pub profile: Option<ProfileName>,
    /// The pipeline it follows; `None` for the one its labels and the settings lead to.
    pub pipeline: Option<PipelineName>,
    /// Whether it goes on by itself once a question of its agent is answered.
    pub wait_for_answers: bool,
}

/// The pull request that a run is to begin from, as a person says it in a terminal.
pub struct PullChoice {
    /// What they call it.
    pub name: String,
    /// Whether the run is to work beside it, whoever opened it.
    pub beside: bool,
    /// What they agree to for this run.
    pub agreed: Agreed,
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
        pull,
        from,
        fork_code,
        branch,
        opens,
        profile,
        pipeline,
        wait_for_answers,
    } = start;
    // Whoever ordered the run saw a commit there and agreed to things, and only the order says to which.
    let agrees_to_fork_code = order.is_none() && fork_code;
    let (from, pull) = match order {
        Some(order) => (order.begins_from().cloned(), None),
        None => (from.map(StartsFrom::Run), pull),
    };
    fit_together(base.as_ref(), from.as_ref(), branch.as_ref(), opens)?;
    let means = Means::here(ctx, base.as_ref(), profile.as_ref(), pipeline.as_ref())?;
    let mut means = means.opening(opens);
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
    let asks = match &from {
        Some(StartsFrom::Pull(seen)) => Some(Asks::Elsewhere(seen)),
        Some(StartsFrom::Run(_)) | None => pull.as_ref().map(Asks::Here),
    };
    let runs_here = Journal::on_this_machine(ctx.locations()?.state_dir(), &principal(ctx));
    let fork_runs = ForkRuns::of(&runs_here);
    let mut works_beside = None;
    let beginning = match (asks, &from) {
        (None, Some(StartsFrom::Run(run))) => {
            let journal = Journal::of(connection.state.runs(), run, principal(ctx));
            let (then, onto) = from_run::read(&journal, means).await?;
            means = onto;
            Some(Beginning::Run(then))
        }
        (None, Some(StartsFrom::Pull(_)) | None) => None,
        (Some(asks), _) => {
            let governed = Governed::of(&connection, &connection.me)?;
            let protects = |branch: &BranchName| governed.protects(branch);
            let There { then, base, beside } =
                from_pull::read(&asks, &means, &fork_runs, protects).await?;
            alone_in(&then, &connection, ctx)?;
            works_beside = beside;
            // A terminal names the pull request alone, so what it is comes with what was read.
            let from = StartsFrom::Pull(then.asked.clone());
            fit_together(None, Some(&from), branch.as_ref(), opens)?;
            means = means.onto(&base)?;
            who_has(&connection, item, &then).await?;
            Some(Beginning::Pull(then))
        }
    };
    if let Some(beginning) = &beginning {
        agreed_to(beginning, agrees_to_fork_code, item)?;
    }
    let has_fork_code = beginning.as_ref().is_some_and(Beginning::has_fork_code);
    let base_of_fork_run = if has_fork_code {
        None
    } else {
        let to = &means.destination;
        let by = in_the_base(
            to,
            &fork_runs,
            beginning.as_ref(),
            agrees_to_fork_code,
            item,
        )?;
        by.cloned()
    };
    if has_fork_code || base_of_fork_run.is_some() {
        means = means.copying_nothing();
    }
    let Means {
        checkout,
        settings,
        destination,
        follows,
    } = means;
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
            let (records, newer) = written_here(&connection, ctx);
            let runs: Vec<_> = records
                .into_iter()
                .map(|record| record.progress.run)
                .collect();
            may_begin(&runs, order.run(), item)?;
            may_begin_beside(&newer, order.run(), item)?;
            order.run().clone()
        }
        None => new_key()?,
    };
    let Followed { pipeline, programs } = follows.of(&detail, &checkout, &settings, ctx).await?;
    let by = if pipeline.is_feature() {
        String::new()
    } else {
        format!(" by the pipeline {}", pipeline.name())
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
        run: Run::new(key.clone(), item, settings.limits).following(pipeline),
        policy: policy(&settings, &programs, base.is_some() || beginning.is_some()),
        related: linked,
        destination,
        beginning,
        base_of_fork_run,
        branch,
        profile: profile.clone(),
    };
    let journal = Journal::of(connection.state.runs(), &key, principal(ctx));
    let (turn, environments) = turn_to_begin(&initial, ctx).await?;
    let begins_from_a_pull = initial.beginning.as_ref().and_then(Beginning::pull);
    let perhaps_there = match begins_from_a_pull {
        // Another start that had the turn before this one is written down by now.
        Some(then) => alone_in(then, &connection, ctx)?,
        None => None,
    };
    let begins_from_a_pull = begins_from_a_pull.is_some();
    let driving = lock_run(&connection, &journal, &key).await?;
    let record = initial
        .persist(|record| journal.write(record))
        .map_err(|error| unwritable(&key, &error))?;
    // Whoever changes the settings from here on finds the run.
    drop(turn);
    let agents = profile.map_or_else(String::new, |name| format!(" with the profile {name}"));
    journal.note(&format!("started for #{item}{agents}{by}"));
    println!("Run {key} of #{item} started{by}; yw run log {key} shows what it does.");
    for told in [works_beside, perhaps_there].into_iter().flatten() {
        println!("{told}");
    }
    let (stop, _signals) = stop_on_signals(&journal);
    let caller = Caller {
        stop: Arc::clone(&stop),
        order,
    };
    let crew = Crew {
        programs,
        environments,
    };
    let driven = drive(
        &connection,
        &journal,
        record,
        Team::new(settings, Some(crew)),
        ctx,
        &caller,
    )
    .await;
    if let Some(order) = order.filter(|order| !order.is_said()) {
        let failure = driven.as_ref().err();
        let ended = end_unbegun(&connection, &journal, failure, Some(order), ctx).await;
        return driven.and(ended);
    }
    if begins_from_a_pull && let Err(failure) = &driven {
        // The start is asked for again as a whole: the pull request may be another one by then.
        let record = read(&journal, &key)?;
        let run = &record.progress.run;
        if *run.state() == State::Preparing && run.workplace().is_none() {
            let ended = end_unbegun(&connection, &journal, Some(failure), None, ctx).await;
            return driven.and(ended);
        }
    }
    driven?;
    drop(driving);
    if wait_for_answers {
        let connection = connection.forgetful();
        watch::wait(&key, &connection, &journal, ctx, stop, true).await?;
    }
    Ok(())
}

/// Proves that no run of this machine that is not over is in the pull request `then`, where the new one is
/// to go on in it; what to tell of those that a newer yw wrote down and that may be there. A journal that
/// cannot be read names no pull request, so its run may be there as well, and nobody hears of it.
///
/// # Errors
/// The refusal that names the run that is there.
fn alone_in(
    then: &PullThen,
    connection: &Connection,
    ctx: &Context,
) -> Result<Option<String>, Failure> {
    match then.asked.way {
        PullWay::Beside => Ok(None),
        PullWay::GoOn => {
            let (records, newer) = written_here(connection, ctx);
            may_go_on_in(&then.asked.pr, records)?;
            may_go_on_beside(&then.asked.pr, &newer)
        }
    }
}

/// What is written down of the runs of this machine, as far as it can be read, and what is known of those
/// that a newer yw wrote down.
fn written_here(connection: &Connection, ctx: &Context) -> (Vec<Record>, Vec<NewerRun>) {
    let (mut records, mut newer) = (Vec::new(), Vec::new());
    for journal in Journal::all(connection.state.runs(), &principal(ctx)) {
        match journal.read() {
            Ok(record) => records.push(record),
            Err(Unread::Newer(run)) => newer.push(run),
            Err(Unread::Broken(_)) => {}
        }
    }
    (records, newer)
}

/// The turn at the run settings of the checkout of the `initial` run, which still say what it is held to,
/// and what the variables of its agents hold by them. There is no turn where no process of this user can
/// change them. A run that is written down while it is had is found by whoever changes them next.
///
/// # Errors
/// A [`Failure`] when the settings changed, or another process has the turn for too long.
async fn turn_to_begin(
    initial: &InitialRun,
    ctx: &Context,
) -> Result<(Option<SettingsTurn>, AgentEnvironments), Failure> {
    let checkout = &initial.checkout;
    let no_turn = |why: &str| {
        let why = format!("The run did not begin: {why}.");
        Failure::refused("run_settings_turn", why)
    };
    let dirs =
        GitDirs::at(checkout).ok_or_else(|| no_turn("its checkout is not there any more"))?;
    let settings = path_of_settings(&dirs);
    // It waits for another process.
    let turn = spawn_blocking(move || SettingsTurn::to_begin(&settings)).await;
    let turn = turn.map_err(|error| {
        tracing::debug!(%error, "the wait for the turn at the run settings was cut short");
        no_turn("the wait for its turn at the run settings was cut short")
    })?;
    let turn = turn.map_err(|error| no_turn(&error.to_string()))?;
    let reviewed = initial.run.pipeline().has_review();
    let environments = verify_unchanged(checkout, &initial.policy, reviewed, ctx)?;
    Ok((turn, environments))
}

/// The key of a run that begins.
///
/// # Errors
/// A [`Failure`] when the key made has no form a run's key may have.
pub(in crate::commands::run) fn new_key() -> Result<RunKey, Failure> {
    let key = format!("r-{:012x}", rand::rng().random::<u64>() & 0xffff_ffff_ffff);
    RunKey::parse(&key).map_err(|error| Failure::config("no_run_key", sentence(&error.to_string())))
}

/// Says why a run did not begin, to whoever gave the `order` for it. One that `failure` left as it was is
/// ended, as it would otherwise stand in the way of the next one asked for.
async fn end_unbegun(
    connection: &Connection,
    journal: &Journal,
    failure: Option<&Failure>,
    order: Option<&Carrying>,
    ctx: &Context,
) -> Result<(), Failure> {
    let failure = failure.map(|failure| Refusal::of(failure, &places(ctx)));
    let mut record = read(journal, journal.key())?;
    // Read before the run is ended: what held it up is not told any more after that.
    let noted = order
        .and_then(Carrying::why)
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
    if let Some(order) = order {
        order.refused(noted.unwrap_or_else(|| "The run was stopped before it began.".into()));
    }
    ended
}
