//! Taking a worktree of a pool for one holder — a session, or one agent of a session — and making
//! it ready to work in.
//!
//! The take offers the server the worktrees this machine can hand out, best first, and asks again
//! every few seconds while every one is held, as long as the caller waits. Once the server hands one
//! over, the holder is recorded on this machine before anything touches the tree, and under the
//! worktree's lock it is cleared of what yw itself left unfinished in it, its work is rescued and it
//! is reset — or prepared, when it was never prepared — then it is marked prepared in its git
//! directory and the record says the reset finished.
//!
//! The same holder asking again (a retried hook, a worktree entered once more) gets its worktree
//! back untouched; only a reset that the record says never finished is resumed, rescue first. A
//! worktree that fails anywhere after the server handed it over is set aside as broken, its hold
//! released, and the next one is tried; the take fails only when none is left.
//!
//! A take under a deadline finishes within it, and never prepares a worktree itself, as a first
//! preparation does not fit. When no prepared worktree is free while the pool still has worktrees
//! nobody works in that are not prepared yet, it starts the preparation of one in the background —
//! unless a worktree of the pool is being prepared, reset or stopped already — and answers at once
//! that the pool is still being prepared. When it has nothing to offer the server at all, every
//! worktree being set aside as broken or in use on this machine, it answers at once that the pool
//! cannot serve, naming the broken ones and how to take them back. It answers busy only when the
//! server named every worktree it offered as held and it waited for one until the deadline less a
//! reset's time. A reset the deadline cut short does not set its worktree aside: the worktree is
//! not at fault. Under a deadline the project's commands write their output to the worktree's log
//! in this machine's state, never to the caller's pipes, which a process they leave running would
//! hold open past the deadline.
//!
//! Takes of one holder go one after another on this machine: one asks the server, and makes ready or
//! gives back what it was handed, before the next one asks.
//!
//! While a take waits, the pool's settings can be changed, and a worktree can be prepared, released or
//! set aside. So the settings are read again before each try, once the take has its turn. For the
//! worktree the server handed over, all that the take goes by is read once more under its lock, and the
//! settings again when the command has ended: a worktree is made ready only for a pool that still has it.
//! One that its holder had ready already stays theirs when the pool was only made smaller, except for a
//! run, which works only in what the pool has by then.

mod background;
mod giving_back;
mod ready;
mod tries;
mod words;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::time::sleep;

use yw_agent_host::ports::Clock;
use yw_client::api::{OwnWorktreeHold, TakeWorktreeRequest, WorktreeOutcome};
use yw_client::{Client, ClientError};
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::report::MachineId;
use yw_domain::slot::Purpose;
use yw_domain::worktree::{AgentKey, WorktreeName};

use crate::commands::worktree::beats;
use crate::commands::worktree::locks::Turn;
use crate::commands::worktree::pool::Pool;
use crate::commands::worktree::project::ProjectCommands;
use crate::commands::worktree::rescue::Author;
use crate::commands::worktree::select::{self, Facts};
use tries::Tries;
use words::{busy_sentence, preparing_sentence, unservable};

/// What a take asks for.
#[derive(Debug, Clone)]
pub struct Ask {
    /// The holder's session.
    pub session: SessionId,
    /// The holder's agent; `None` for the session itself.
    pub agent: Option<AgentKey>,
    /// Why.
    pub purpose: Purpose,
    /// The work item, by local id.
    pub item: Option<ItemId>,
    /// How long to wait for a free worktree.
    pub wait: Duration,
    /// When the whole take must be over, counted from its start.
    pub deadline: Option<Duration>,
    /// How often a waiting take asks again.
    pub poll_every: Duration,
}

/// A worktree made ready for its holder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TakenWorktree {
    /// The worktree.
    pub worktree: WorktreeName,
    /// Its directory.
    pub path: PathBuf,
    /// The holder's session.
    pub session_id: SessionId,
    /// The holder's agent; `None` for the session itself.
    pub agent: Option<AgentKey>,
    /// Whether the holder held it already and got it back untouched.
    pub again: bool,
    /// Whether it was prepared for this take, rather than reset.
    pub prepared: bool,
    /// The branch its earlier work was rescued on, when it held any.
    pub rescued: Option<String>,
}

/// What a take came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    /// The holder holds this worktree, ready to work in.
    Took(TakenWorktree),
    /// Every worktree that could be handed out stayed held for the time given.
    Busy {
        /// Who holds them, as a sentence.
        sentence: String,
        /// The holds of the worktrees offered, as the server named them.
        held: Vec<OwnWorktreeHold>,
    },
    /// A take under a deadline found no prepared worktree free while the pool still has worktrees
    /// nobody works in that are not prepared yet: the pool cannot serve one in time, though not
    /// every worktree is held.
    Preparing {
        /// Which worktrees are being prepared, or wait to be, as a sentence.
        sentence: String,
        /// The worktree whose preparation the take started in the background.
        preparing: Option<WorktreeName>,
    },
}

/// Why a take ended without an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TakeError {
    /// The server refused or gave no decision.
    Server(ClientError),
    /// Every worktree the server handed over failed to become ready; the sentence says why.
    Unusable(String),
}

/// Clears a worktree of what yw itself left unfinished there, which is nobody's work.
pub trait Leftovers {
    /// Takes away what is left in the worktree at `dir`; one that holds nothing of the kind is left
    /// as it is.
    ///
    /// # Errors
    /// Why it could not be cleared, as the end of a sentence.
    fn clear(&self, dir: &Path) -> Result<(), String>;
}

/// What a take works with.
pub struct Taker<'a, P: ProjectCommands> {
    /// The server.
    pub client: &'a Client,
    /// This machine.
    pub machine: MachineId,
    /// The pool as it was read last.
    pub pool: &'a Pool,
    /// The project's commands.
    pub commands: &'a P,
    /// What clears a worktree before its work is rescued.
    pub leftovers: &'a dyn Leftovers,
    /// The time.
    pub clock: &'a dyn Clock,
    /// Who a rescue commit is made as.
    pub author: Author,
    /// Where the take says what it does along the way.
    pub notes: &'a dyn Fn(&str),
}

impl<P: ProjectCommands> Taker<'_, P> {
    /// Takes a worktree for the holder `ask` names and makes it ready.
    ///
    /// # Errors
    /// [`TakeError::Server`] for the server's refusal or silence; [`TakeError::Unusable`] when
    /// every worktree handed over failed to become ready.
    pub async fn take(&self, ask: &Ask) -> Result<Taken, TakeError> {
        let took = self.take_with_policy(ask, false).await;
        took.map(|(taken, _)| taken)
    }

    /// Takes and resets only a prepared worktree, and answers the pool that it is of too: it is another
    /// one than the take began with when the pool was changed meanwhile.
    ///
    /// # Errors
    /// As for [Self::take], including when no prepared worktree can be offered.
    #[cfg(unix)]
    pub async fn take_prepared(&self, ask: &Ask) -> Result<(Taken, Pool), TakeError> {
        self.take_with_policy(ask, true).await
    }

    async fn take_with_policy(
        &self,
        ask: &Ask,
        prepared_only: bool,
    ) -> Result<(Taken, Pool), TakeError> {
        let mut tries = Tries::of(ask, prepared_only);
        let mut pool = self.pool.clone();
        loop {
            let turn;
            (pool, turn) = self.in_turn(pool, ask, &tries).await?;
            if let Some(taken) = self.of(&pool).attempt(ask, &mut tries, turn).await? {
                return Ok((taken, pool));
            }
        }
    }

    /// The `pool` as its file says it now, once it is the turn of the holder who asks, and that turn.
    async fn in_turn(
        &self,
        mut pool: Pool,
        ask: &Ask,
        tries: &Tries,
    ) -> Result<(Pool, Turn), TakeError> {
        loop {
            let turn = self.of(&pool).turn(ask, tries).await?;
            let now = pool.reread();
            let now = now.map_err(|failure| TakeError::Unusable(failure.message))?;
            if now.id() == pool.id() {
                return Ok((now, turn));
            }
            pool = now;
        }
    }

    /// The same take of the `pool`.
    fn of<'p>(&'p self, pool: &'p Pool) -> Taker<'p, P> {
        Taker {
            client: self.client,
            machine: self.machine.clone(),
            pool,
            commands: self.commands,
            leftovers: self.leftovers,
            clock: self.clock,
            author: self.author.clone(),
            notes: self.notes,
        }
    }

    /// Offers the server the worktrees that can be handed out now, and makes the one it chooses ready, all
    /// in the holder's `turn`. `None` when the take is to look at the pool again, after a while when every
    /// worktree is held.
    async fn attempt(
        &self,
        ask: &Ask,
        tries: &mut Tries,
        turn: Turn,
    ) -> Result<Option<Taken>, TakeError> {
        let (deadline, prepared_only) = (tries.deadline, tries.prepared_only);
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(TakeError::Unusable(
                tries.failures_in(self.pool).map_or_else(
                    || "No worktree could be made ready in the time given.".to_owned(),
                    |failures| {
                        format!(
                            "No worktree of this pool could be made ready in the time given: {failures}."
                        )
                    },
                ),
            ));
        }
        let facts = self.facts(ask, tries);
        let names = select::candidates(&facts, !tries.takes_only_prepared());
        let offered = !names.is_empty();
        let mut held = Vec::new();
        if offered {
            let request = self.request(ask, names);
            let took = self
                .client
                .take_worktree(&request)
                .await
                .map_err(TakeError::Server)?;
            beats::served(self.pool.state(), self.clock.now());
            match (took.outcome, took.worktree) {
                (WorktreeOutcome::Took, Some(name)) => {
                    let is_offered = request.names.contains(&name);
                    if prepared_only && !is_offered {
                        return Err(TakeError::Unusable(
                            "The session's existing worktree is no longer available for this run."
                                .to_owned(),
                        ));
                    }
                    if !is_offered && tries.is_given_back(&self.pool.path(&name)) {
                        return Err(TakeError::Unusable(format!(
                            "{name} could not be used, and the server still holds it for the one who asked. Run yw worktree release {name}, then try again."
                        )));
                    }
                    let ready = self.ready(ask, &name, took.again, tries).await;
                    let not_ready = match ready {
                        Ok(taken) => return Ok(Some(Taken::Took(taken))),
                        Err(not_ready) => not_ready,
                    };
                    self.give_back(ask, &name, &not_ready).await;
                    tries.gave_back(self.pool, name, not_ready);
                    return Ok(None);
                }
                (WorktreeOutcome::Took, None) | (WorktreeOutcome::Busy, _) => held = took.held,
            }
        }
        if !offered && let Some(failures) = tries.failures_in(self.pool) {
            return Err(TakeError::Unusable(format!(
                "No worktree of this pool could be made ready: {failures}."
            )));
        }
        if prepared_only && !offered {
            return Err(TakeError::Unusable(
                "No prepared worktree of this pool is available. Prepare one with yw worktree prepare or wait for its current holder."
                    .to_owned(),
            ));
        }
        if !prepared_only && deadline.is_some() {
            let unprepared = select::unprepared(&facts);
            if !unprepared.is_empty() {
                let preparing = self.prepare_in_background(&facts);
                return Ok(Some(Taken::Preparing {
                    sentence: preparing_sentence(&unprepared, preparing.as_ref()),
                    preparing,
                }));
            }
            if !offered {
                return Err(TakeError::Unusable(self.unservable_sentence(&facts)));
            }
        }
        let left = tries.wait_until.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            drop(turn);
            sleep(left.min(ask.poll_every)).await;
            return Ok(None);
        }
        Ok(Some(Taken::Busy {
            sentence: busy_sentence(&held, &facts),
            held,
        }))
    }

    /// The turn of the holder who asks, at this pool.
    async fn turn(&self, ask: &Ask, tries: &Tries) -> Result<Turn, TakeError> {
        let agent = ask.agent.as_ref();
        let turn = self.pool.turn(ask.session, agent, tries.patience()).await;
        turn.map_err(|error| {
            tracing::debug!(error = %error, "the turn of a worktree's holder could not be taken");
            TakeError::Unusable("yw could not lock its files for this take on this machine.".to_owned())
        })?
        .ok_or_else(|| {
            TakeError::Unusable(
                "Another yw is still taking a worktree for the same session or agent. Wait until it ends, then try again."
                    .to_owned(),
            )
        })
    }

    /// What this machine knows of each worktree, those that failed in this take left out.
    fn facts(&self, ask: &Ask, tries: &Tries) -> Vec<Facts> {
        let now = self.clock.now();
        self.pool
            .names()
            .iter()
            .filter(|name| !tries.failed(&self.pool.path(name)))
            .map(|name| self.pool.facts(name, ask.session, ask.agent.as_ref(), now))
            .collect()
    }

    fn request(&self, ask: &Ask, names: Vec<WorktreeName>) -> TakeWorktreeRequest {
        TakeWorktreeRequest {
            session_id: ask.session,
            machine: self.machine.clone(),
            pool: self.pool.id().clone(),
            names,
            agent: ask.agent.clone(),
            purpose: ask.purpose.clone(),
            item: ask.item,
            learned_item: None,
        }
    }

    /// What a take under a deadline says when it had nothing to offer the server: which worktrees
    /// are set aside as broken, why, and how each is taken back, and which are in use here.
    fn unservable_sentence(&self, facts: &[Facts]) -> String {
        let files = self.pool.files();
        let broken: Vec<(&WorktreeName, Option<String>)> = facts
            .iter()
            .filter(|facts| facts.broken)
            .map(|facts| {
                let reason = files.broken(&facts.name).map(|broken| broken.reason);
                (&facts.name, reason)
            })
            .collect();
        let in_use: Vec<&WorktreeName> = facts
            .iter()
            .filter(|facts| facts.in_use && !facts.broken)
            .map(|facts| &facts.name)
            .collect();
        unservable(&broken, &in_use)
    }

    /// Starts `yw worktree prepare` in the background for the first worktree that needs it,
    /// unless a worktree of the pool is locked; answers it when one was started.
    fn prepare_in_background(&self, facts: &[Facts]) -> Option<WorktreeName> {
        let name = select::to_prepare(facts)?;
        match background::prepare(self.pool.checkout().root(), &name) {
            Ok(()) => {
                (self.notes)(&format!(
                    "{name} is not prepared yet; yw started preparing it in the background."
                ));
                Some(name)
            }
            Err(error) => {
                tracing::debug!(error = %error, "a background preparation could not start");
                None
            }
        }
    }
}
