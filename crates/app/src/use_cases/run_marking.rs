//! What a member keeps of a run of theirs: its name and those of its sessions, their note about it, whether
//! it stays at the top of their runs or is put away, and how much of it they saw.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_domain::run::marks::{MarksChange, MarksRefused, RunMarks};
use yw_domain::run::{KeptRun, RunKey};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::Store;
use crate::use_cases::run_steps::own_run;
use crate::work::Work;

/// Changes what members keep of their runs. All of it but the name is theirs alone, and no change of it
/// is an event.
pub struct RunMarking {
    store: Arc<dyn Store>,
}

impl RunMarking {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
        }
    }

    /// Changes what `change` names of the caller's marks on their run.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a run nobody reported
    /// and for another member's, in the same words; [`AppError::RunMarks`] when a run that goes on
    /// was to be put away, or a session that the run does not name was to be called something;
    /// [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`] when the project takes no changes;
    /// [`AppError::Store`] when the store fails.
    pub async fn change(
        &self,
        actor: &Actor,
        run: RunKey,
        change: MarksChange,
    ) -> Result<(), AppError> {
        self.mark(actor, run, |marks, kept| {
            marks.changed(change, kept.turn(), kept.report.sessions.as_ref())
        })
        .await
    }

    /// Notes that the caller saw their run as it stood at the turn `shown`.
    ///
    /// # Errors
    /// Those of [`Self::change`], but for [`AppError::RunMarks`].
    pub async fn see(&self, actor: &Actor, run: RunKey, shown: u64) -> Result<(), AppError> {
        self.mark(actor, run, |marks, kept| Ok(marks.seen(shown, kept.turn())))
            .await
    }

    async fn mark(
        &self,
        actor: &Actor,
        run: RunKey,
        decide: impl FnOnce(RunMarks, &KeptRun) -> Result<RunMarks, MarksRefused> + Send,
    ) -> Result<(), AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let kept = own_run(&mut work, actor, run).await?;
        let named = BTreeSet::from([kept.run.clone()]);
        let mut marked = work.run_marks(actor.project, &named).await?;
        let before = marked.remove(&kept.run).unwrap_or_default();
        let after = decide(before.clone(), &kept)?;
        if after == before {
            return Ok(());
        }
        work.save_run_marks(actor.project, &kept.run, &after)
            .await?;
        work.commit_quietly().await
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use yw_domain::handle::Handle;
    use yw_domain::run::agents::{AgentProgramName, RunAgent};
    use yw_domain::run::marks::{RunName, RunNote, SessionNames};
    use yw_domain::run::sessions::{RunSessions, SessionNumber};
    use yw_domain::run::{RunItem, RunItems, RunReport, RunStanding, RunState};

    use super::*;
    use crate::use_cases::testing::Env;
    use crate::use_cases::{RemoveMember, ReportedRuns};

    fn key() -> RunKey {
        RunKey::parse("r-0123456789ab").unwrap()
    }

    /// Bob's run is over; it had one session.
    async fn run_over() -> Env {
        let env = Env::new().await;
        let agent = RunAgent {
            program: AgentProgramName::parse("some-agent").unwrap(),
            model: None,
            effort: None,
        };
        let report = RunReport {
            seq: 3,
            standing: RunStanding {
                state: RunState::Merged,
                held_up: false,
                round: 1,
                checks: None,
            },
            reason: None,
            items: RunItems::new(vec![RunItem {
                item: env.item("gh:acme/widgets#7").await,
                claimed_at: None,
            }])
            .unwrap(),
            machine: None,
            spending: None,
            story: None,
            pipeline: None,
            sessions: Some(RunSessions::begun(None, agent, env.deps.clock.now())),
            began: None,
            drift: None,
        };
        let runs = ReportedRuns::new(&env.deps);
        runs.report(&env.bob.actor, key(), report).await.unwrap();
        env
    }

    async fn kept(env: &Env) -> Option<RunMarks> {
        let mut tx = env.deps.store.read().await.unwrap();
        let named = BTreeSet::from([key()]);
        let mut kept = tx.run_marks(env.project, &named).await.unwrap();
        kept.remove(&key())
    }

    fn named() -> MarksChange {
        MarksChange {
            name: Some(Some(RunName::parse("Half up").unwrap())),
            session_names: BTreeMap::from([(
                SessionNumber::FIRST,
                Some(RunName::parse("The rounding").unwrap()),
            )]),
            note: Some(Some(RunNote::parse("Ask about the fee.").unwrap())),
            archived: Some(true),
            ..MarksChange::default()
        }
    }

    #[tokio::test]
    async fn only_the_member_who_runs_a_run_marks_it() {
        let env = run_over().await;
        let marking = RunMarking::new(&env.deps);
        for (who, refused) in [
            (&env.alice.actor, "not_found"),
            (&env.importer, "forbidden"),
        ] {
            let named = marking.change(who, key(), named()).await.unwrap_err();
            let seen = marking.see(who, key(), 3).await.unwrap_err();
            assert_eq!([named.code(), seen.code()], [refused; 2]);
        }
        assert_eq!(kept(&env).await, None);
    }

    #[tokio::test]
    async fn the_notes_and_session_names_of_a_removed_member_go_and_the_names_everybody_read_stay()
    {
        let env = run_over().await;
        let marking = RunMarking::new(&env.deps);
        let bob = &env.bob.actor;
        marking.change(bob, key(), named()).await.unwrap();
        marking.see(bob, key(), 3).await.unwrap();
        let whole = RunMarks {
            name: Some(RunName::parse("Half up").unwrap()),
            session_names: serde_json::from_str(r#"{"1":"The rounding"}"#).unwrap(),
            note: Some(RunNote::parse("Ask about the fee.").unwrap()),
            pinned: false,
            archived_seq: Some(3),
            seen_seq: 3,
        };
        assert_eq!(kept(&env).await, Some(whole.clone()));
        RemoveMember::new(&env.deps)
            .execute(&env.alice.actor, &Handle::parse("bob").unwrap())
            .await
            .unwrap();
        let left = RunMarks {
            note: None,
            session_names: SessionNames::default(),
            ..whole
        };
        assert_eq!(kept(&env).await, Some(left));
    }
}
