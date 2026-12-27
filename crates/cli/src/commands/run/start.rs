//! Starting a run of an item.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use rand::RngExt as _;
use yw_client::api::ItemFile;
use yw_domain::item::ItemKey;
use yw_domain::radar::BranchName;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::pipeline::PipelineName;
use yw_run::{Run, RunKey};
use yw_run_local::{Pictures, Progress};

use super::super::item_files;
use super::super::journal::Journal;
use super::super::journal::envelope::Unread;
use super::super::journal::record::{Destination, LinkedClaim, Policy, Record};
use super::super::order::{Carrying, Refusal, may_begin, may_begin_beside, places};
use super::super::wording::why;
use super::caller::Caller;
use super::drive::drive;
use super::means::{Followed, Means};
use super::policy::policy;
use super::refusals::unwritable;
use super::saved::{lock_run, principal, read};
use super::stepping::broken;
use super::stop::stop_on_signals;
use super::{end_here, watch};
use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};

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
    /// The pipeline it follows; `None` for the one its labels and the settings lead to.
    pub pipeline: Option<PipelineName>,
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
        pipeline,
        wait_for_answers,
    } = start;
    let Means {
        checkout,
        settings,
        destination,
        follows,
    } = Means::here(ctx, base.as_ref(), profile.as_ref(), pipeline.as_ref())?;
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
            let (mut runs, mut newer) = (Vec::new(), Vec::new());
            for journal in Journal::all(connection.state.runs(), &principal(ctx)) {
                match journal.read() {
                    Ok(record) => runs.push(record.progress.run),
                    Err(Unread::Newer(run)) => newer.push(run),
                    Err(Unread::Broken(_)) => {}
                }
            }
            may_begin(&runs, order.run(), item)?;
            may_begin_beside(&newer, order.run(), item)?;
            order.run().clone()
        }
        None => new_key()?,
    };
    let Followed { pipeline, programs } =
        follows.of(&detail.item, &checkout, &settings, ctx).await?;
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
    journal.note(&format!("started for #{item}{agents}{by}"));
    println!("Run {key} of #{item} started{by}; yw run log {key} shows what it does.");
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
pub(in crate::commands::run) fn new_key() -> Result<RunKey, Failure> {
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
    let mut record = read(journal, order.run())?;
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

// A new run always has a destination. Only a journal from an older client can lack one.
pub(super) struct InitialRun {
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
    pub(super) fn persist(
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
                replies: 0,
                why: String::new(),
                changes: Vec::new(),
                by_template: None,
                pictures: Pictures::default(),
                views: Vec::new(),
                no_views: String::new(),
            },
            preparing_tree: None,
            lease: None,
            policy: Some(self.policy),
            told: false,
            hold: None,
            noted_answer: None,
            answered_hold: None,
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

#[cfg(test)]
pub(super) mod initial_journal {
    use super::*;
    use yw_run_local::RunFile;

    /// A run as it starts, with nothing done yet.
    pub(in crate::commands::run::work) fn initial() -> InitialRun {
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
