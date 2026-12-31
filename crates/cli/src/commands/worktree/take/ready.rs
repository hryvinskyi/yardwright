//! Making the worktree the server handed over ready for its holder.

use std::time::Instant;

use time::OffsetDateTime;

use yw_client::state::{BrokenWorktree, WorktreeHoldRecord};
use yw_domain::worktree::WorktreeName;

use super::tries::{NotReady, Tries};
use super::words::clause;
use super::{Ask, TakenWorktree, Taker};
use crate::commands::worktree::pool::Pool;
use crate::commands::worktree::project::{Output, ProjectCommands, Site, Step, StepFailed};
use crate::commands::worktree::rescue::{Author, WorktreeGit};

/// What this machine knows of a worktree and of the one who takes it. Another yw can change it until the
/// worktree's lock is had.
struct Standing {
    prepared: bool,
    /// Why it is set aside, when it is.
    broken: Option<BrokenWorktree>,
    /// The record of the taker as its holder.
    record: Option<WorktreeHoldRecord>,
}

impl Standing {
    /// Whether the taker had it made ready before: for a managed run, by a take of such a run.
    fn is_ready_for_its_holder(&self, managed_run: bool) -> bool {
        let done =
            |record: &WorktreeHoldRecord| record.reset_done && (!managed_run || record.managed_run);
        self.prepared && self.record.as_ref().is_some_and(done)
    }
}

impl<P: ProjectCommands> Taker<'_, P> {
    /// Makes the worktree the server handed over ready for the holder.
    pub(super) async fn ready(
        &self,
        ask: &Ask,
        name: &WorktreeName,
        again: bool,
        tries: &Tries,
    ) -> Result<TakenWorktree, NotReady> {
        let managed_run = tries.prepared_only;
        let taken = |prepared: bool, rescued: Option<String>| TakenWorktree {
            worktree: name.clone(),
            path: self.pool.path(name),
            session_id: ask.session,
            agent: ask.agent.clone(),
            again,
            prepared,
            rescued,
        };
        let before = self.standing(ask, name);
        if again && before.is_ready_for_its_holder(managed_run) {
            return Ok(taken(false, None));
        }
        if tries.takes_only_prepared() && !before.prepared {
            return Err(NotReady::unprepared());
        }
        if !again {
            self.remember(name, ask, self.clock.now(), false, managed_run);
        }
        let was_recorded = self.record(ask, name).is_some();
        let lock = self.pool.lock(name, tries.patience()).await;
        let lock = lock.map_err(|error| {
            tracing::debug!(error = %error, "a worktree's lock could not be taken");
            NotReady::failed(
                "its lock could not be taken on this machine".to_owned(),
                false,
            )
        })?;
        let Some(_lock) = lock else {
            return Err(NotReady::failed(
                "another yw is still preparing, resetting or stopping it".to_owned(),
                false,
            ));
        };
        let pool = self.still_with(name)?;
        let standing = self.standing(ask, name);
        if again && standing.is_ready_for_its_holder(managed_run) {
            return Ok(taken(false, None));
        }
        if let Some(broken) = &standing.broken {
            return Err(NotReady::changed(format!(
                "it is set aside ({}), and yw worktree prepare {name} takes it back",
                clause(&broken.reason)
            )));
        }
        self.still_held(ask, name, was_recorded)?;
        if again && standing.record.is_none() && standing.prepared && !managed_run {
            self.remember(name, ask, self.clock.now(), true, managed_run);
            return Ok(taken(false, None));
        }
        if tries.takes_only_prepared() && !standing.prepared {
            return Err(NotReady::unprepared());
        }
        let taken_at = standing
            .record
            .map_or_else(|| self.clock.now(), |record| record.taken_at);
        self.remember(name, ask, taken_at, false, managed_run);
        let is_recorded = self.record(ask, name).is_some();
        if let Err(error) = self.pool.files().mark_taken(name) {
            tracing::debug!(error = %error, "the free and stopped marks could not be cleared");
        }
        let rescued = self.rescue(name)?;
        self.run(standing.prepared, &pool, name, tries.deadline)?;
        self.pool.mark_prepared(name).map_err(|error| {
            tracing::debug!(error = %error, "a worktree could not be marked prepared");
            NotReady::failed(error.reason(), true)
        })?;
        self.still_with(name)?;
        self.still_held(ask, name, is_recorded)?;
        self.remember(name, ask, taken_at, true, managed_run);
        Ok(taken(!standing.prepared, rescued))
    }

    fn standing(&self, ask: &Ask, name: &WorktreeName) -> Standing {
        Standing {
            prepared: self.pool.is_prepared(name),
            broken: self.pool.files().broken(name),
            record: self.record(ask, name),
        }
    }

    /// What this machine recorded of the one who asks as the holder of the worktree `name`.
    fn record(&self, ask: &Ask, name: &WorktreeName) -> Option<WorktreeHoldRecord> {
        let record = self.pool.files().hold(name);
        record.filter(|record| record.is_of(ask.session, ask.agent.as_ref()))
    }

    /// That the worktree `name` was neither released nor taken by another holder on this machine since it
    /// had a record of the one who asks, when it had one. A hold that was ended at the server only does
    /// not show here.
    fn still_held(
        &self,
        ask: &Ask,
        name: &WorktreeName,
        was_recorded: bool,
    ) -> Result<(), NotReady> {
        if was_recorded && self.record(ask, name).is_none() {
            return Err(NotReady::changed("it was released meanwhile".to_owned()));
        }
        Ok(())
    }

    /// The pool as its file says it now, when the worktree `name` is still one of it.
    fn still_with(&self, name: &WorktreeName) -> Result<Pool, NotReady> {
        let has_it = |now: &Pool| now.id() == self.pool.id() && now.names().contains(name);
        let now = self.pool.reread().ok().filter(has_it);
        now.ok_or_else(|| NotReady::changed("the pool was changed meanwhile".to_owned()))
    }

    /// Resets the worktree `name` when it is `prepared`, and prepares it otherwise, by the settings of
    /// the `pool`.
    fn run(
        &self,
        prepared: bool,
        pool: &Pool,
        name: &WorktreeName,
        deadline: Option<Instant>,
    ) -> Result<(), NotReady> {
        let settings = pool.settings();
        let (step, command) = if prepared {
            (Step::Reset, &settings.reset)
        } else {
            (Step::Prepare, &settings.prepare)
        };
        let limit = deadline.map_or(step.limit(), |deadline| {
            step.limit()
                .min(deadline.saturating_duration_since(Instant::now()))
        });
        let path = self.pool.path(name);
        let site = Site {
            name,
            path: &path,
            base: &settings.base,
            checkout: self.pool.checkout().root(),
        };
        let log = self.pool.log(name);
        let output = if deadline.is_some() {
            Output::Log(&log)
        } else {
            Output::Stderr
        };
        self.commands
            .run_to(step, command, &site, limit, output)
            .map_err(|failed| {
                let reason = match output {
                    Output::Log(log) => {
                        format!("{}; its output is in {}", failed.reason(), log.display())
                    }
                    Output::Stderr => failed.reason(),
                };
                let cut_short =
                    limit < step.limit() && matches!(failed, StepFailed::TimedOut { .. });
                NotReady::failed(reason, !cut_short)
            })
    }

    /// Saves the worktree's work on a rescue branch when it holds work nothing else keeps; leaves
    /// alone a worktree that is not a git worktree yet. What yw left unfinished in it is cleared
    /// first, even under a rebase or a merge: whoever finishes that would commit it.
    fn rescue(&self, name: &WorktreeName) -> Result<Option<String>, NotReady> {
        if !self.pool.exists(name) {
            return Ok(None);
        }
        let path = self.pool.path(name);
        let broken = |reason: String| NotReady::failed(reason, true);
        self.leftovers.clear(&path).map_err(|reason| {
            broken(format!(
                "what yw left unfinished in it could not be cleared: {reason}"
            ))
        })?;
        let git = WorktreeGit::new(&path);
        if let Some(operation) = git.in_progress().map_err(|error| broken(error.reason()))? {
            return Err(broken(format!(
                "{operation} is in progress in it; finish or abort it, then run yw worktree prepare {name}"
            )));
        }
        if !git.needs_rescue().map_err(|error| broken(error.reason()))? {
            return Ok(None);
        }
        let author = Author {
            name: self.author.name.clone(),
            email: git.email().unwrap_or_else(|| self.author.email.clone()),
        };
        let rescue = git
            .rescue(name, self.clock.now(), &author)
            .map_err(|error| broken(error.reason()))?;
        let mut notice = format!(
            "{name} held work nothing else kept; it is saved on the branch {} before the worktree is reused.",
            rescue.branch
        );
        if let Some(untracked) = rescue.untracked_sentence() {
            notice.push(' ');
            notice.push_str(&untracked);
        }
        (self.notes)(&notice);
        Ok(Some(rescue.branch))
    }

    fn remember(
        &self,
        name: &WorktreeName,
        ask: &Ask,
        taken_at: OffsetDateTime,
        done: bool,
        managed_run: bool,
    ) {
        let record = WorktreeHoldRecord {
            session_id: ask.session,
            agent: ask.agent.clone(),
            purpose: Some(ask.purpose.clone()),
            item: ask.item,
            item_learned: false,
            managed_run,
            taken_at,
            reset_done: done,
            code_key: None,
        };
        // The record is written up to three times in one take, and what stays undeleted is told once.
        let tell = |text: &str| {
            if done {
                (self.notes)(text);
            }
        };
        if let Err(error) = self.pool.remember_hold(name, &record, &tell) {
            tracing::debug!(error = %error, "a worktree's holder could not be recorded");
        }
    }
}
