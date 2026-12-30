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
use yw_domain::run::start_point::{Agreed, NewBranchName, OpensAs, StartsFrom};
use yw_run::{Run, RunKey, State};
use yw_run_local::AgentEnvironments;

use super::super::item_files;
use super::super::journal::Journal;
use super::super::journal::envelope::{NewerRun, Unread};
use super::super::journal::record::{Beginning, Record};
use super::super::order::{Carrying, Refusal, fit_together, may_begin, may_begin_beside, places};
use super::super::settings::path_of_settings;
use super::super::setup::SettingsTurn;
use super::super::wording::why;
use super::caller::Caller;
use super::crew::{Crew, Team};
use super::drive::drive;
use super::means::{Followed, Means};
use super::policy::{policy, verify_unchanged};
use super::refusals::unwritable;
use super::saved::{lock_run, principal, read};
use super::stepping::broken;
use super::stop::stop_on_signals;
use super::{end_here, watch};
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
#[path = "start/related.rs"]
mod related;
#[path = "start/source.rs"]
mod source;

pub(super) use fork_code::{ForkRuns, may_go_onto, may_take_its_base};
use fork_code::{agreed_beside, agreed_to};
use initial::InitialRun;
#[cfg(test)]
pub(super) use initial::initial_journal;
pub(in crate::commands::run) use offered::offered_here;
use related::claims_on;
use source::{Asking, Found, Source, alone_in};

/// What a person is told who agreed to the code of a fork where no journal tells of any.
const UNKNOWN_CODE: &str = "yw knows of no code of a fork there. As you agreed to such code, the run gets no private file of the checkout, and whoever begins from its work is asked again.";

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
    let means = means.opening(opens);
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
    let runs_here = Journal::on_this_machine(ctx.locations()?.state_dir(), &principal(ctx));
    let fork_runs = ForkRuns::of(&runs_here);
    let asking = Asking {
        connection: &connection,
        ctx,
        item,
        fork_runs: &fork_runs,
        branch: branch.as_ref(),
        opens,
    };
    let Found {
        beginning,
        means,
        told: works_beside,
    } = Source::of(from, pull).read(means, &asking).await?;
    if let Some(beginning) = &beginning {
        agreed_to(beginning, agrees_to_fork_code, item)?;
    }
    let agreed_fork_code = agreed_beside(
        &means.destination,
        &fork_runs,
        beginning.as_ref(),
        agrees_to_fork_code,
        item,
    )?;
    let has_fork_code = beginning.as_ref().is_some_and(Beginning::has_fork_code);
    let means = if has_fork_code || agreed_fork_code.is_some() {
        means.copying_nothing()
    } else {
        means
    };
    let Means {
        checkout,
        settings,
        destination,
        follows,
    } = means;
    let related = claims_on(related, item, &connection).await?;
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
        related,
        destination,
        beginning,
        agreed_fork_code,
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
    let agreed = record.agreed_fork_code.as_ref();
    let is_unknown = agreed.is_some_and(|code| code.run.is_none());
    let unknown = is_unknown.then(|| UNKNOWN_CODE.to_owned());
    for told in [works_beside, perhaps_there, unknown].into_iter().flatten() {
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
