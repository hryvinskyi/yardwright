//! The managed runs of the project's members, as the machines they run on report them.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_domain::event::{EventKind, RunMoved};
use yw_domain::first_steps::FirstStep;
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, MemberId};
use yw_domain::run::marks::RunMarks;
use yw_domain::run::view::PictureDigest;
use yw_domain::run::{KeptRun, Reported, RunKey, RunReport, decide_report};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing};
use crate::named::Names;
use crate::ports::{Clock, EventNotifier, PictureStands, Store};
use crate::use_cases::lookups::existing_item;
use crate::use_cases::run_pictures::{follow_story, stands_named_by};
use crate::work::Work;

/// What became of a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunTaken {
    /// The number of the report kept now.
    pub seq: u64,
    /// Whether that is the one just sent.
    pub taken: bool,
    /// The pictures its story names that the server waits for, in the order of the story.
    pub wanted: Vec<PictureDigest>,
}

/// A run, with the handle of the member who runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedRun {
    /// The run, as the reader may read it.
    pub run: KeptRun,
    /// Who runs it.
    pub holder: Handle,
    /// What became of the pictures the story the reader reads names; one that is not here did not come
    /// yet.
    pub pictures: PictureStands,
}

/// A run, with what the member who runs it keeps of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkedRun {
    /// The run.
    pub named: NamedRun,
    /// What its member keeps of it, as the reader may read it.
    pub marks: RunMarks,
}

/// Keeps what members' machines report of their runs, and reads it back.
pub struct ReportedRuns {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl ReportedRuns {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Takes a report of the caller's run. The first one makes the run theirs, unless another
    /// member holds a claim made under its key; one that is not later than the report kept changes
    /// nothing. The pictures that the story named before and names no more go.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for another member's run,
    /// in the words of one that does not exist, and for an unknown item; [`AppError::Store`] when
    /// the store fails.
    pub async fn report(
        &self,
        actor: &Actor,
        run: RunKey,
        report: RunReport,
    ) -> Result<RunTaken, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let before = work.reported_run(actor.project, &run).await?;
        let owner = match &before {
            Some(kept) => Some(kept.member),
            None => claimed_under(&mut work, &run).await?,
        };
        if owner.is_some_and(|owner| owner != actor.member) {
            return Err(AppError::NotFound(Missing::Run(run)));
        }
        let stored = before.as_ref().map(|kept| &kept.report);
        let moved = match decide_report(stored, &report) {
            Reported::Taken { moved } => moved,
            Reported::Known => {
                let wanted = match &before {
                    Some(kept) => follow_story(&mut work, Some(kept), kept).await?,
                    None => Vec::new(),
                };
                return Ok(RunTaken {
                    seq: stored.map_or(report.seq, |kept| kept.seq),
                    taken: false,
                    wanted,
                });
            }
        };
        for named in report.items.all() {
            existing_item(&mut work, named.item).await?;
        }
        let kept = KeptRun::reported(before.as_ref(), run, actor.member, report, now);
        work.save_reported_run(actor.project, &kept).await?;
        let taken = FirstStep::shown_by_report(&kept.report);
        work.save_first_steps(actor.project, actor.member, &taken)
            .await?;
        let wanted = follow_story(&mut work, before.as_ref(), &kept).await?;
        // Others see no difference when a run calls its member for another reason, tells of a session or
        // says how its pull request went apart from it.
        let tells_its_member = kept.calls_since(before.as_ref())
            || kept.tells_of_sessions_since(before.as_ref())
            || kept.tells_of_drift_since(before.as_ref());
        if moved || tells_its_member {
            work.record(now, EventKind::RunMoved(RunMoved::of(&kept)))
                .await?;
        }
        work.commit(&*self.notifier).await?;
        Ok(RunTaken {
            seq: kept.report.seq,
            taken: true,
            wanted,
        })
    }

    /// The runs that work or worked on one of `items`, the one started last first. Why one stopped
    /// is told to the member who runs it alone.
    ///
    /// # Errors
    /// [`AppError::Unauthorized`] when the caller is no longer a member; [`AppError::Store`] when
    /// the store fails.
    pub async fn on_items(
        &self,
        actor: &Actor,
        items: &BTreeSet<ItemId>,
    ) -> Result<Vec<NamedRun>, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        named_on(&mut work, actor, items).await
    }

    /// The runs that work or worked on `item`, as [`Self::on_items`] reads them, each with what its
    /// member keeps of it. Another member reads the name they gave it and nothing else of that.
    ///
    /// # Errors
    /// As [`Self::on_items`].
    pub async fn on_item(&self, actor: &Actor, item: ItemId) -> Result<Vec<MarkedRun>, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let runs = named_on(&mut work, actor, &BTreeSet::from([item])).await?;
        let keys = runs.iter().map(|named| named.run.run.clone()).collect();
        let mut marks = work.run_marks(actor.project, &keys).await?;
        let marked = runs.into_iter().map(|named| {
            let marks = marks.remove(&named.run.run).unwrap_or_default();
            MarkedRun {
                marks: if named.run.member == actor.member {
                    marks
                } else {
                    marks.as_read_by_others()
                },
                named,
            }
        });
        Ok(marked.collect())
    }
}

/// The runs that work or worked on one of `items`, as `actor` may read them, the one started last first.
async fn named_on(
    work: &mut Work,
    actor: &Actor,
    items: &BTreeSet<ItemId>,
) -> Result<Vec<NamedRun>, AppError> {
    let runs = work.runs_on_items(actor.project, items).await?;
    let names = Names::load(work).await?;
    let runs = runs.into_iter().map(|run| run.as_read_by(actor.member));
    let runs: Vec<KeptRun> = runs.collect();
    let mut pictures = stands_named_by(work, &runs).await?;
    runs.into_iter()
        .map(|run| {
            Ok(NamedRun {
                holder: names.handle(run.member)?,
                pictures: pictures.remove(&run.run).unwrap_or_default(),
                run,
            })
        })
        .collect()
}

/// Who holds a claim made under `run`, which every member reads on the claim.
async fn claimed_under(work: &mut Work, run: &RunKey) -> Result<Option<MemberId>, AppError> {
    let project = work.project_id();
    let claims = work.claims(project).await?;
    let made = claims
        .iter()
        .find(|claim| claim.run.as_deref() == Some(run.as_str()));
    Ok(made.map(|claim| claim.member))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use time::{Duration, OffsetDateTime};

    use yw_domain::run::agents::{AgentProgramName, RunAgent};
    use yw_domain::run::drift::ToldDrift;
    use yw_domain::run::sessions::RunSessions;
    use yw_domain::run::{RunItem, RunItems, RunReason, RunStanding, RunState};

    use super::*;
    use crate::use_cases::testing::Env;
    use crate::use_cases::{ClaimItem, ClaimItemInput};

    const RUN: &str = "r-0123456789ab";

    fn key() -> RunKey {
        RunKey::parse(RUN).unwrap()
    }

    fn report(seq: u64, state: RunState, item: ItemId) -> RunReport {
        RunReport {
            seq,
            standing: RunStanding {
                state,
                held_up: false,
                round: 1,
                checks: None,
            },
            reason: RunReason::of("the disk is full"),
            items: RunItems::new(vec![RunItem {
                item,
                claimed_at: None,
            }])
            .unwrap(),
            machine: None,
            spending: None,
            story: None,
            pipeline: None,
            sessions: None,
            began: None,
            drift: None,
        }
    }

    /// What `reader` reads of the runs on `item`: each run's state, and why it stopped.
    async fn read(
        runs: &ReportedRuns,
        reader: &Actor,
        item: ItemId,
    ) -> Vec<(String, RunState, Option<String>)> {
        let found = runs.on_items(reader, &BTreeSet::from([item])).await;
        let told = found.unwrap().into_iter().map(|named| {
            let report = named.run.report;
            (
                named.holder.to_string(),
                report.standing.state,
                report.reason.map(String::from),
            )
        });
        told.collect()
    }

    #[tokio::test]
    async fn only_its_own_member_reports_a_run_and_reads_why_it_stopped() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#7").await;
        let runs = ReportedRuns::new(&env.deps);
        let bob = &env.bob.actor;
        let stopped = report(1, RunState::Stopped, item);
        runs.report(bob, key(), stopped).await.unwrap();

        let admin = &env.alice.actor;
        let merged = report(2, RunState::Merged, item);
        assert!(matches!(
            runs.report(admin, key(), merged).await,
            Err(AppError::NotFound(Missing::Run(_)))
        ));
        assert_eq!(
            read(&runs, admin, item).await,
            [("bob".to_owned(), RunState::Stopped, None)]
        );
        let why = Some("the disk is full".to_owned());
        assert_eq!(
            read(&runs, bob, item).await,
            [("bob".to_owned(), RunState::Stopped, why)]
        );
    }

    #[tokio::test]
    async fn a_run_nobody_reported_yet_is_the_one_whose_member_holds_the_claim_made_under_it() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#7").await;
        let claim = ClaimItemInput {
            item,
            session: env.bob.session,
            areas: Vec::new(),
            branches: BTreeMap::new(),
            wide: None,
            kind: None,
        };
        let bob = &env.bob.actor;
        let claims = ClaimItem::new(&env.deps);
        claims.execute(bob, claim).await.unwrap();
        let mut tx = env.deps.store.begin().await.unwrap();
        let mut claim = tx.claim(env.project, item).await.unwrap().unwrap();
        claim.run = Some(RUN.to_owned());
        tx.save_claim(env.project, &claim).await.unwrap();
        tx.commit().await.unwrap();

        let runs = ReportedRuns::new(&env.deps);
        let first = || report(1, RunState::Implementing, item);
        assert!(matches!(
            runs.report(&env.alice.actor, key(), first()).await,
            Err(AppError::NotFound(Missing::Run(_)))
        ));
        assert!(runs.report(bob, key(), first()).await.unwrap().taken);
    }

    #[tokio::test]
    async fn a_report_is_announced_once_and_not_when_a_working_run_only_loses_its_reason() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#7").await;
        let runs = ReportedRuns::new(&env.deps);
        let bob = &env.bob.actor;
        let before = env.events().await.len();
        let checking = report(1, RunState::Checking, item);
        let told_why = RunReport {
            reason: None,
            ..report(2, RunState::Checking, item)
        };
        let late = report(1, RunState::Implementing, item);
        let mut answers = Vec::new();
        for next in [checking.clone(), checking, told_why, late] {
            let answer = runs.report(bob, key(), next).await.unwrap();
            answers.push((answer.seq, answer.taken));
        }
        assert_eq!(answers, [(1, true), (1, false), (2, true), (2, false)]);
        let told = env.kinds_after(before).await;
        assert!(
            matches!(&told[..], [EventKind::RunMoved(moved)]
                if moved.state == RunState::Checking && moved.items == [item]),
            "{told:?}"
        );
    }

    #[tokio::test]
    async fn a_run_that_calls_its_member_for_another_reason_is_announced() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#7").await;
        let runs = ReportedRuns::new(&env.deps);
        let bob = &env.bob.actor;
        let held = |seq, reason: &str| {
            let mut report = report(seq, RunState::Checking, item);
            report.standing.held_up = true;
            report.reason = RunReason::of(reason);
            report
        };
        runs.report(bob, key(), held(1, "the network is away"))
            .await
            .unwrap();
        for (seq, reason, announced) in [(2, "the network is away", 0), (3, "no space left", 1)] {
            let before = env.events().await.len();
            let next = held(seq, reason);
            runs.report(bob, key(), next).await.unwrap();
            assert_eq!(env.kinds_after(before).await.len(), announced, "{reason}");
        }
    }

    #[tokio::test]
    async fn a_run_whose_pull_request_went_apart_from_it_is_announced_though_others_see_no_difference()
     {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#7").await;
        let runs = ReportedRuns::new(&env.deps);
        let bob = &env.bob.actor;
        let waits = |seq| report(seq, RunState::WaitingForPerson, item);
        runs.report(bob, key(), waits(1)).await.unwrap();
        let before = env.events().await.len();
        let left = ToldDrift {
            unpublished: true,
            ..ToldDrift::default()
        };
        let apart = RunReport {
            drift: left.drift(),
            ..waits(2)
        };
        runs.report(bob, key(), apart).await.unwrap();
        let announced = env.kinds_after(before).await;
        assert!(
            matches!(&announced[..], [EventKind::RunMoved(_)]),
            "{announced:?}"
        );
    }

    #[tokio::test]
    async fn a_run_that_goes_on_in_another_session_is_announced_though_others_see_no_difference() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#7").await;
        let runs = ReportedRuns::new(&env.deps);
        let bob = &env.bob.actor;
        let agent = || RunAgent {
            program: AgentProgramName::parse("Agent One").unwrap(),
            model: None,
            effort: None,
        };
        let mut sessions = RunSessions::begun(None, agent(), OffsetDateTime::UNIX_EPOCH);
        let told = |seq, sessions: &RunSessions| RunReport {
            sessions: Some(sessions.clone()),
            ..report(seq, RunState::Checking, item)
        };
        runs.report(bob, key(), told(1, &sessions)).await.unwrap();
        let before = env.events().await.len();
        let later = OffsetDateTime::UNIX_EPOCH + Duration::hours(1);
        sessions.begin_next(None, agent(), later).unwrap();
        runs.report(bob, key(), told(2, &sessions)).await.unwrap();
        let announced = env.kinds_after(before).await;
        assert!(
            matches!(&announced[..], [EventKind::RunMoved(_)]),
            "{announced:?}"
        );
    }
}
