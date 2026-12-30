//! The steps of the managed runs: their member's machine sends them, and that member alone reads
//! them. To everybody else, an admin included, a run's steps do not exist.

use std::sync::Arc;

use yw_domain::run::sessions::SessionNumber;
use yw_domain::run::step::RunStep;
use yw_domain::run::words::KeptWords;
use yw_domain::run::{KeptRun, RunHelper, RunKey};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing};
use crate::ports::{EventNotifier, StepPage, StepsOf, Store};
use crate::work::Work;

/// How far a run's steps were taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepsTaken {
    /// The number of the last step taken; the next one goes on from it.
    pub after: u64,
    /// Whether the run has as many as are kept of one: no more are taken.
    pub full: bool,
}

/// A page of a run's steps, with the run as it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFeed {
    /// The run.
    pub run: KeptRun,
    /// The steps, by their numbers.
    pub steps: Vec<RunStep>,
    /// Whether there are others past them, on the side that was asked for.
    pub more: bool,
    /// Every helper of the run, or of the session that was asked for, the one started first first.
    pub helpers: Vec<RunHelper>,
    /// What the caller said to it and it has not written down yet.
    pub words: Option<KeptWords>,
}

/// Keeps the steps of runs, and reads them back.
pub struct RunSteps {
    store: Arc<dyn Store>,
    notifier: Arc<dyn EventNotifier>,
}

impl RunSteps {
    /// The most steps of one page.
    pub const PAGE: u32 = 100;

    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Takes the steps of the caller's run that go on from the last one taken; with none, only
    /// answers how far they were taken.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a run nobody reported
    /// and for another member's, in the same words; [`AppError::Store`] when the store fails.
    pub async fn take(
        &self,
        actor: &Actor,
        run: RunKey,
        steps: Vec<RunStep>,
    ) -> Result<StepsTaken, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut kept = own_run(&mut work, actor, run).await?;
        let before = kept.steps;
        let taken = kept.steps.take(steps);
        if kept.steps != before {
            work.save_reported_run(actor.project, &kept).await?;
            work.add_run_steps(actor.project, &kept.run, &taken).await?;
            work.commit(&*self.notifier).await?;
        }
        Ok(StepsTaken {
            after: kept.steps.through,
            full: kept.steps.full,
        })
    }

    /// A page of the steps of the caller's run, of one `session` or of all. One the run does not name
    /// has no steps.
    ///
    /// # Errors
    /// [`AppError::NotFound`] for a run nobody reported and for another member's, in the same
    /// words; [`AppError::Store`] when the store fails.
    pub async fn read(
        &self,
        actor: &Actor,
        run: RunKey,
        whose: &StepsOf,
        session: Option<SessionNumber>,
        page: StepPage,
    ) -> Result<RunFeed, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let run = own_run(&mut work, actor, run).await?;
        let one_more = Self::PAGE + 1;
        let mut steps = work
            .run_steps(actor.project, &run.run, whose, session, page, one_more)
            .await?;
        let more = u32::try_from(steps.len()).is_ok_and(|read| read == one_more);
        if more {
            match page {
                StepPage::After(_) => steps.pop(),
                StepPage::Last | StepPage::Before(_) => Some(steps.remove(0)),
            };
        }
        let of_helpers = work
            .run_helper_words(actor.project, &run.run, session)
            .await?;
        let words = work.run_words(actor.project, &run.run).await?;
        Ok(RunFeed {
            run,
            steps,
            more,
            helpers: RunHelper::told_by(of_helpers),
            words: words.filter(KeptWords::wait),
        })
    }
}

/// The run of that key, when it is the caller's.
pub(super) async fn own_run(
    work: &mut Work,
    actor: &Actor,
    run: RunKey,
) -> Result<KeptRun, AppError> {
    work.reported_run(actor.project, &run)
        .await?
        .filter(|kept| kept.member == actor.member)
        .ok_or(AppError::NotFound(Missing::Run(run)))
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use yw_domain::handle::Handle;
    use yw_domain::item::{FileKind, FileName, SendingKey};
    use yw_domain::run::step::RunStepBody;
    use yw_domain::run::words::WordPicture;
    use yw_domain::run::{RunItem, RunItems, RunReport, RunStanding, RunState};

    use super::*;
    use crate::use_cases::testing::Env;
    use crate::use_cases::{Prune, RemoveMember, ReportedRuns};

    fn key() -> RunKey {
        RunKey::parse("r-0123456789ab").unwrap()
    }

    /// Bob's run came to `state`, and with `lost` as its only step.
    async fn run_with_a_step(state: RunState) -> Env {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#7").await;
        let report = RunReport {
            seq: 1,
            standing: RunStanding {
                state,
                held_up: false,
                round: 1,
                checks: None,
            },
            reason: None,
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
        };
        let bob = &env.bob.actor;
        let runs = ReportedRuns::new(&env.deps);
        runs.report(bob, key(), report).await.unwrap();
        let step = RunStep {
            seq: 1,
            at: env.deps.clock.now(),
            agent: None,
            session: None,
            turn: None,
            body: RunStepBody::Lost,
        };
        let steps = RunSteps::new(&env.deps);
        steps.take(bob, key(), vec![step]).await.unwrap();
        env
    }

    /// How many steps are kept of Bob's run, and how far they were taken.
    async fn kept(env: &Env) -> (usize, u64) {
        let mut tx = env.deps.store.read().await.unwrap();
        let project = env.bob.actor.project;
        let run = tx.reported_run(project, &key()).await.unwrap().unwrap();
        let steps = tx
            .run_steps(project, &key(), &StepsOf::Agent, None, StepPage::Last, 9)
            .await
            .unwrap();
        (steps.len(), run.steps.through)
    }

    #[tokio::test]
    async fn a_page_says_whether_there_are_steps_past_it_on_the_side_asked_for() {
        let env = run_with_a_step(RunState::Implementing).await;
        let bob = &env.bob.actor;
        let steps = RunSteps::new(&env.deps);
        let last = u64::from(RunSteps::PAGE) + 1;
        let lost = |seq| RunStep {
            seq,
            at: env.deps.clock.now(),
            agent: None,
            session: None,
            turn: None,
            body: RunStepBody::Lost,
        };
        let others = (2..=last).map(lost).collect();
        steps.take(bob, key(), others).await.unwrap();
        for (page, numbers, more) in [
            (StepPage::Last, 2..=last, true),
            (StepPage::Before(last), 1..=last - 1, false),
            (StepPage::After(0), 1..=last - 1, true),
            (StepPage::After(1), 2..=last, false),
        ] {
            let feed = steps
                .read(bob, key(), &StepsOf::Agent, None, page)
                .await
                .unwrap();
            let read: Vec<u64> = feed.steps.iter().map(|step| step.seq).collect();
            assert_eq!(read, numbers.collect::<Vec<_>>(), "{page:?}");
            assert_eq!(feed.more, more, "{page:?}");
        }
        let second = SessionNumber::new(2).ok();
        let of_the_second = RunStep {
            session: second,
            ..lost(last + 1)
        };
        steps.take(bob, key(), vec![of_the_second]).await.unwrap();
        let feed = steps
            .read(bob, key(), &StepsOf::Agent, second, StepPage::Last)
            .await
            .unwrap();
        let read: Vec<u64> = feed.steps.iter().map(|step| step.seq).collect();
        assert_eq!((read, feed.more), (vec![last + 1], false));
    }

    #[tokio::test]
    async fn steps_are_kept_30_days_after_the_end_and_90_after_the_last_word_of_a_silent_run() {
        for (state, days) in [(RunState::Merged, 30), (RunState::Implementing, 90)] {
            let env = run_with_a_step(state).await;
            env.advance(Duration::days(days));
            Prune::new(&env.deps).execute().await.unwrap();
            assert_eq!(kept(&env).await, (1, 1), "{state:?}");
            env.advance(Duration::seconds(1));
            Prune::new(&env.deps).execute().await.unwrap();
            assert_eq!(kept(&env).await, (0, 1), "{state:?}");
        }
    }

    #[tokio::test]
    async fn the_steps_of_a_project_that_moved_away_go_at_their_date_too() {
        let env = run_with_a_step(RunState::Merged).await;
        env.move_away(None).await;
        env.advance(Duration::days(31));
        Prune::new(&env.deps).execute().await.unwrap();
        assert_eq!(kept(&env).await, (0, 1));
    }

    /// Bob adds the picture `p-<number>` for his run and names it in no words.
    async fn add_a_picture(env: &Env, number: u32) {
        let picture = WordPicture {
            key: SendingKey::parse(&format!("p-{number}")).unwrap(),
            name: FileName::parse("cart.png").unwrap(),
            kind: FileKind::Png,
            size: 3,
        };
        let (project, now) = (env.project, env.deps.clock.now());
        let mut tx = env.deps.store.begin().await.unwrap();
        tx.insert_word_picture(project, &key(), &picture, now, vec![1, 2, 3])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn pictures_no_words_named_go_after_a_day_from_a_project_that_moved_away_too() {
        let env = run_with_a_step(RunState::Implementing).await;
        for number in 0..12 {
            add_a_picture(&env, number).await;
        }
        env.advance(Duration::hours(24));
        add_a_picture(&env, 12).await;
        env.advance(Duration::seconds(1));
        env.move_away(None).await;
        let report = Prune::new(&env.deps).execute().await.unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        let mut tx = env.deps.store.read().await.unwrap();
        let young = SendingKey::parse("p-12").unwrap();
        let kept = tx.word_picture(env.project, &key(), &young).await.unwrap();
        assert!(kept.is_some());
        let count = tx.count_word_pictures(env.project, &key()).await.unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn what_a_pass_removed_is_reported_beside_the_steps_it_could_not_remove() {
        let env = run_with_a_step(RunState::Merged).await;
        env.advance(Duration::days(100));
        // The projects are listed in the first transaction, the files of notes never sent go in the
        // second, and the project is swept in the third.
        env.fakes.store.fail_commit_in(4);
        let report = Prune::new(&env.deps).execute().await.unwrap();
        assert_eq!(kept(&env).await, (1, 1));
        let failed: Vec<_> = report.failed.iter().map(|(project, _)| *project).collect();
        assert_eq!(failed, [env.project]);
        let pruned: Vec<_> = report.pruned.iter().map(|(project, _)| *project).collect();
        assert_eq!(pruned, [env.project]);
    }

    #[tokio::test]
    async fn the_steps_of_a_removed_member_go_and_their_run_stays() {
        let env = run_with_a_step(RunState::Merged).await;
        RemoveMember::new(&env.deps)
            .execute(&env.alice.actor, &Handle::parse("bob").unwrap())
            .await
            .unwrap();
        assert_eq!(kept(&env).await, (0, 1));
    }
}
