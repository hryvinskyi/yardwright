//! A run's exclusive use of a prepared worktree of the checkout's pool.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use yw_agent_host::ports::Clock;
use yw_client::api::{BeatWorktreesRequest, OwnWorktreeHold, WorktreeBeat, WorktreeRelease};
use yw_client::branch::top_branch;
use yw_client::checkout::Checkout;
use yw_client::git_dirs::GitDirs;
use yw_client::paths::same_dir;
use yw_client::state::{BeatBy, WorktreeHoldRecord};
use yw_client::{Client, ClientError, ClientOptions};
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::report::MachineId;
use yw_domain::slot::Purpose;
use yw_domain::worktree::{PoolId, WorktreeName};
use yw_run::RunKey;
use yw_run_local::Trees;

use super::journal::Journal;
use super::unfinished_copies::UnfinishedCopies;
use crate::commands::worktree::pool::Pool;
use crate::commands::worktree::project::ShellCommands;
use crate::commands::worktree::rescue::Author;
use crate::commands::worktree::take::{Ask, Taker};
use crate::commands::worktree::{machine, release_hold, took};
use crate::context::{Connection, Context};
use crate::failure::Failure;
use crate::guard::SystemClock;

const BEAT_EVERY: Duration = Duration::from_secs(30);
/// The next try after one the server did not hear.
const BEAT_AGAIN: Duration = Duration::from_secs(5);
/// How long a run works on while the server hears nothing of it. The server keeps a session's hold
/// for hours, and nobody else on this machine takes the worktree meanwhile, because the hold's own
/// record here is checked at every beat. The time a machine sleeps does not count.
pub(super) const UNHEARD_LIMIT: Duration = Duration::from_secs(30 * 60);
const BEAT_LIMIT: Duration = Duration::from_secs(5);
const RELEASE_LOCK_WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Lease {
    pub(super) session: SessionId,
    pub(super) path: PathBuf,
    checkout: PathBuf,
    item: ItemId,
    purpose: Purpose,
    machine: MachineId,
    pool: PoolId,
    worktree: WorktreeName,
    #[serde(with = "time::serde::rfc3339")]
    taken_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    recorded_at: OffsetDateTime,
}

/// Why a beat did not confirm the hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Missed {
    /// The server gave no answer of its own, which says nothing of the hold.
    Unheard(&'static str),
    /// The worktree may not be this run's any more.
    Lost(&'static str),
}

impl Lease {
    pub(super) async fn take(
        connection: &Connection,
        ctx: &Context,
        checkout: &Path,
        session: SessionId,
        item: ItemId,
        key: &RunKey,
        deadline: Instant,
    ) -> Result<Self, Failure> {
        let pool = locate_pool(checkout, ctx)?;
        verify_project(&pool, connection)?;
        let current = connection.checkout.as_ref().ok_or_else(lease_lost)?;
        let recorded_git = GitDirs::at(checkout).ok_or_else(lease_lost)?;
        let current_git = GitDirs::around(current.root()).ok_or_else(lease_lost)?;
        if !recorded_git.same_repository(&current_git)
            || !same_dir(pool.checkout().root(), checkout)
            || current.named_repo() != pool.checkout().named_repo()
        {
            return Err(Failure::refused(
                "run_checkout_changed",
                "Resume the run from its recorded repository before taking a worktree.",
            ));
        }
        let locations = ctx.locations()?;
        let machine = machine(&locations)?;
        let purpose = run_purpose(key)?;
        let prior = before_deadline(deadline, holds(&connection.client, &machine, pool.id()))
            .await?
            .map_err(|error| connection.failed(error))?;
        if prior
            .iter()
            .find(|hold| session_holds(hold, session))
            .is_some_and(|hold| hold.item != Some(item) || hold.purpose != purpose)
        {
            return Err(lease_lost());
        }
        let taker = Taker {
            client: &connection.client,
            machine: machine.clone(),
            pool: &pool,
            commands: &ShellCommands,
            leftovers: &UnfinishedCopies::of(pool.checkout().root()),
            clock: &SystemClock,
            author: Author::of(&connection.me.member),
            notes: &|note| ctx.printer.note(note),
        };
        let ask = Ask {
            session,
            agent: None,
            purpose: purpose.clone(),
            item: Some(item),
            wait: Duration::ZERO,
            deadline: Some(deadline.saturating_duration_since(Instant::now())),
            poll_every: Duration::from_secs(1),
        };
        let taken = took(
            connection,
            before_deadline(deadline, taker.take_prepared(&ask)).await?,
        )?;
        let remote = before_deadline(deadline, holds(&connection.client, &machine, pool.id()))
            .await?
            .map_err(|error| connection.failed(error))?;
        let hold = remote
            .iter()
            .find(|hold| {
                session_holds(hold, session)
                    && hold.worktree == taken.worktree
                    && hold.item == Some(item)
                    && hold.purpose == purpose
            })
            .ok_or_else(lease_lost)?;
        let local = pool.files().hold(&taken.worktree).ok_or_else(lease_lost)?;
        let lease = Self {
            session,
            path: taken.path,
            checkout: pool.checkout().root().to_path_buf(),
            item,
            purpose,
            machine,
            pool: pool.id().clone(),
            worktree: taken.worktree,
            taken_at: hold.taken_at,
            recorded_at: local.taken_at,
        };
        lease.check_pool(&pool)?;
        Ok(lease)
    }

    pub(super) fn check_local(&self, checkout: &Path, ctx: &Context) -> Result<(), Failure> {
        if !same_dir(checkout, &self.checkout) {
            return Err(lease_lost());
        }
        self.check_pool(&self.local_pool(ctx)?)
    }

    pub(super) fn check_pool(&self, pool: &Pool) -> Result<(), Failure> {
        if pool.id() != &self.pool
            || !same_dir(pool.checkout().root(), &self.checkout)
            || !pool.names().contains(&self.worktree)
            || !same_dir(&pool.path(&self.worktree), &self.path)
            || !pool.is_prepared(&self.worktree)
            || !pool
                .files()
                .hold(&self.worktree)
                .is_some_and(|hold| self.local_hold(&hold))
        {
            return Err(lease_lost());
        }
        Ok(())
    }

    pub(super) async fn confirm(
        &self,
        connection: &Connection,
        ctx: &Context,
    ) -> Result<(), Failure> {
        if self.confirm_if_present(connection, ctx).await? {
            Ok(())
        } else {
            Err(lease_lost())
        }
    }

    /// A successful server lookup can prove that the original hold has ended. A failed
    /// lookup or unverified local record leaves cleanup pending without touching the tree.
    pub(super) async fn confirm_if_present(
        &self,
        connection: &Connection,
        ctx: &Context,
    ) -> Result<bool, Failure> {
        let pool = self.connected_pool(connection, ctx)?;
        let held = holds(&connection.client, &self.machine, &self.pool)
            .await
            .map_err(|error| connection.failed(error))?;
        let present = held.iter().any(|hold| self.remote_hold(hold));
        if present {
            self.check_pool(&pool)?;
        }
        Ok(present)
    }

    /// Gives the worktree back, once what the run copied into it is gone.
    ///
    /// # Errors
    /// The run still holds it: some of that is still there, or the server did not take it back.
    pub(super) async fn release(
        &self,
        connection: &Connection,
        trees: &Trees,
        ctx: &Context,
    ) -> Result<(), Failure> {
        let pool = self.connected_pool(connection, ctx)?;
        let _lock = release_lock(&pool, &self.worktree).await?;
        let held = holds(&connection.client, &self.machine, &self.pool)
            .await
            .map_err(|error| connection.failed(error))?;
        let Some(hold) = held.iter().find(|hold| session_holds(hold, self.session)) else {
            // A successful release can have lost its answer. Keep any replacement record.
            let files = pool.files();
            if !held.iter().any(|hold| hold.worktree == self.worktree)
                && files
                    .hold(&self.worktree)
                    .is_some_and(|hold| self.local_hold(&hold))
            {
                self.clear_copied(trees)?;
                files.forget_hold(&self.worktree).map_err(local_state)?;
                files
                    .mark_free(&self.worktree, SystemClock.now())
                    .map_err(local_state)?;
            }
            return Ok(());
        };
        if !self.remote_hold(hold) {
            return Err(lease_lost());
        }
        self.check_pool(&pool)?;
        self.clear_copied(trees)?;
        release_session(connection, &pool, self.machine.clone(), self.session).await
    }

    fn clear_copied(&self, trees: &Trees) -> Result<(), Failure> {
        trees.clear_copied(&self.path).map_err(|error| {
            tracing::debug!(%error, "the copied files could not be removed from the slot");
            Failure::refused(
                "run_cleanup_pending",
                "The files that run.copy put into the pool worktree could not be removed, so the run still holds it. Resume the run to retry cleanup.",
            )
        })
    }

    /// Releases an acquisition that may have reached the server before its lease was journaled.
    pub(super) async fn release_unrecorded(
        connection: &Connection,
        ctx: &Context,
        checkout: &Path,
        session: SessionId,
        item: ItemId,
        key: &RunKey,
    ) -> Result<(), Failure> {
        let pool = locate_pool(checkout, ctx)?;
        verify_project(&pool, connection)?;
        let machine = machine(&ctx.locations()?)?;
        let purpose = run_purpose(key)?;
        let held = holds(&connection.client, &machine, pool.id())
            .await
            .map_err(|error| connection.failed(error))?;
        let Some(initial) = held.iter().find(|hold| session_holds(hold, session)) else {
            return Ok(());
        };
        if initial.purpose != purpose || initial.item != Some(item) {
            return Err(lease_lost());
        }
        let _lock = release_lock(&pool, &initial.worktree).await?;
        let held = holds(&connection.client, &machine, pool.id())
            .await
            .map_err(|error| connection.failed(error))?;
        let Some(current) = held.iter().find(|hold| session_holds(hold, session)) else {
            return Ok(());
        };
        if current.worktree != initial.worktree
            || current.taken_at != initial.taken_at
            || current.purpose != purpose
            || current.item != Some(item)
        {
            return Err(lease_lost());
        }
        release_session(connection, &pool, machine, session).await
    }

    pub(super) fn watch(
        &self,
        connection: &Connection,
        ctx: &Context,
        stop: Arc<AtomicBool>,
        journal: &Journal,
        unheard_limit: Duration,
    ) -> Result<Watch, Failure> {
        let pool = self.connected_pool(connection, ctx)?;
        self.check_pool(&pool)?;
        let lease = self.clone();
        let client = connection
            .client
            .separate(ClientOptions::default())
            .map_err(|error| connection.failed(error))?;
        let (done, done_rx) = mpsc::channel();
        let journal = journal.clone();
        let thread = thread::Builder::new()
            .name("yw-pool-heartbeat".to_owned())
            .spawn(move || {
                let note = |text: &str| journal.note(text);
                let watched =
                    lease.watch_until_done(&client, &pool, &stop, &done_rx, unheard_limit, &note);
                if let Err(reason) = watched
                    && !stop.swap(true, Ordering::AcqRel)
                {
                    journal.note(&format!("stop_lease {reason}"));
                }
            })
            .map_err(local_state)?;
        Ok(Watch {
            done,
            thread: Some(thread),
        })
    }

    fn watch_until_done(
        &self,
        client: &Client,
        pool: &Pool,
        stop: &AtomicBool,
        done: &Receiver<()>,
        unheard_limit: Duration,
        note: &dyn Fn(&str),
    ) -> Result<(), &'static str> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "heartbeat_runtime_failed")?;
        let mut unheard_since = None;
        while !stop.load(Ordering::Acquire) && done.try_recv().is_err() {
            let beat = runtime
                .block_on(async { tokio::time::timeout(BEAT_LIMIT, self.beat(client, pool)).await })
                .unwrap_or(Err(Missed::Unheard("heartbeat_timeout")));
            let next = match beat {
                Ok(()) => {
                    if unheard_since.take().is_some() {
                        note("lease_heard");
                    }
                    BEAT_EVERY
                }
                Err(Missed::Lost(reason)) => return Err(reason),
                Err(Missed::Unheard(reason)) => {
                    if unheard_since.is_none() {
                        note(&format!("lease_unheard {reason}"));
                    }
                    if unheard_since.get_or_insert_with(Instant::now).elapsed() >= unheard_limit {
                        return Err(reason);
                    }
                    BEAT_AGAIN
                }
            };
            if done.recv_timeout(next) != Err(RecvTimeoutError::Timeout) {
                break;
            }
        }
        Ok(())
    }

    async fn beat(&self, client: &Client, pool: &Pool) -> Result<(), Missed> {
        self.check_pool(pool)
            .map_err(|_| Missed::Lost("local_hold_invalid"))?;
        let held = holds(client, &self.machine, &self.pool)
            .await
            .map_err(|error| heartbeat_error(&error, "hold_lookup_failed"))?;
        if !held.iter().any(|hold| self.remote_hold(hold)) {
            return Err(Missed::Lost("remote_hold_missing"));
        }
        let seen_at = SystemClock.now();
        let request = BeatWorktreesRequest {
            session_id: self.session,
            machine: self.machine.clone(),
            pool: self.pool.clone(),
            repo: Some(pool.checkout().named_repo()),
            beats: vec![WorktreeBeat {
                worktree: self.worktree.clone(),
                holder_session: self.session,
                agent: None,
                seen_at,
                branch: top_branch(&self.path),
            }],
        };
        let answer = client
            .beat_worktrees(&request)
            .await
            .map_err(|error| heartbeat_error(&error, "heartbeat_request_failed"))?;
        if !answer.kept.iter().any(|hold| {
            hold.worktree == self.worktree
                && hold.holder_session == self.session
                && hold.agent.is_none()
                && hold.item == Some(self.item)
        }) {
            return Err(Missed::Lost("heartbeat_not_kept"));
        }
        self.check_pool(pool)
            .map_err(|_| Missed::Lost("local_hold_changed"))?;
        let holder = BeatBy {
            session_id: self.session,
            agent: None,
        };
        pool.files()
            .touch_beat(&self.worktree, seen_at, Some(&holder))
            .map_err(|_| Missed::Lost("local_beat_write_failed"))
    }

    fn local_pool(&self, ctx: &Context) -> Result<Pool, Failure> {
        locate_pool(&self.checkout, ctx)
    }

    fn connected_pool(&self, connection: &Connection, ctx: &Context) -> Result<Pool, Failure> {
        let pool = self.local_pool(ctx)?;
        verify_project(&pool, connection)?;
        if pool.id() != &self.pool || machine(&ctx.locations()?)? != self.machine {
            return Err(lease_lost());
        }
        Ok(pool)
    }

    fn local_hold(&self, hold: &WorktreeHoldRecord) -> bool {
        hold.managed_run
            && hold.is_of(self.session, None)
            && hold.purpose.as_ref() == Some(&self.purpose)
            && hold.item == Some(self.item)
            && hold.taken_at == self.recorded_at
            && hold.reset_done
    }

    fn remote_hold(&self, hold: &OwnWorktreeHold) -> bool {
        session_holds(hold, self.session)
            && hold.worktree == self.worktree
            && hold.item == Some(self.item)
            && hold.purpose == self.purpose
            && hold.taken_at == self.taken_at
    }
}

// Do not put remote messages, URLs or local paths into the activity log.
fn heartbeat_error(error: &ClientError, fallback: &'static str) -> Missed {
    match error {
        ClientError::Timeout { .. } => Missed::Unheard("heartbeat_timeout"),
        ClientError::Network { .. } => Missed::Unheard("heartbeat_network"),
        ClientError::Unauthorized { .. } => Missed::Lost("heartbeat_unauthorized"),
        // A server that restarts, or a proxy in front of it that finds none.
        ClientError::Refused { status, .. } | ClientError::Unexpected { status, .. }
            if *status >= 500 =>
        {
            Missed::Unheard(fallback)
        }
        ClientError::Outdated { .. }
        | ClientError::Conflict { .. }
        | ClientError::Refused { .. }
        | ClientError::ServerTooOld { .. }
        | ClientError::Unexpected { .. } => Missed::Lost(fallback),
    }
}

pub(super) struct Watch {
    done: Sender<()>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.done.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn session_holds(hold: &OwnWorktreeHold, session: SessionId) -> bool {
    hold.session_id == session && hold.agent.is_none()
}

fn locate_pool(checkout: &Path, ctx: &Context) -> Result<Pool, Failure> {
    let checkout = Checkout::discover(checkout)
        .map_err(|_| lease_lost())?
        .ok_or_else(lease_lost)?;
    Pool::locate(&checkout, ctx.locations()?.state_dir()).map(|(pool, _)| pool)
}

fn verify_project(pool: &Pool, connection: &Connection) -> Result<(), Failure> {
    let settings = pool.checkout().config();
    if settings.server != connection.key.server || settings.project != connection.key.project {
        return Err(lease_lost());
    }
    Ok(())
}

fn run_purpose(key: &RunKey) -> Result<Purpose, Failure> {
    Purpose::parse(&format!("run {key}")).map_err(|_| lease_lost())
}

async fn release_lock(pool: &Pool, name: &WorktreeName) -> Result<File, Failure> {
    pool.lock(name, RELEASE_LOCK_WAIT)
        .await
        .map_err(local_state)?
        .ok_or_else(|| {
            Failure::refused(
                "worktree_busy",
                "The pool worktree is still locked on this machine.",
            )
        })
}

async fn release_session(
    connection: &Connection,
    pool: &Pool,
    machine: MachineId,
    session: SessionId,
) -> Result<(), Failure> {
    let release = WorktreeRelease::Holder {
        holder_session: session,
        agent: None,
    };
    match release_hold(connection, pool, machine, session, release).await {
        Ok(_) => Ok(()),
        Err(error) if error.code == "worktree_not_held" => Ok(()),
        Err(error) => Err(error),
    }
}

async fn holds(
    client: &Client,
    machine: &MachineId,
    pool: &PoolId,
) -> Result<Vec<OwnWorktreeHold>, ClientError> {
    let response = client.worktrees(Some(machine)).await?;
    Ok(response
        .pools
        .into_iter()
        .find(|entry| &entry.machine == machine && &entry.pool == pool)
        .map_or_else(Vec::new, |entry| entry.holds))
}

async fn before_deadline<T>(
    deadline: Instant,
    future: impl Future<Output = T>,
) -> Result<T, Failure> {
    tokio::time::timeout_at(deadline.into(), future)
        .await
        .map_err(|_| {
            Failure::refused(
                "worktree_timeout",
                "The run ran out of time while taking its pool worktree.",
            )
        })
}

fn lease_lost() -> Failure {
    Failure::refused(
        "run_pool_lease_lost",
        "The run's original pool worktree hold could not be verified.",
    )
}

fn local_state(error: std::io::Error) -> Failure {
    tracing::debug!(%error, "the run's pool lease state could not be updated");
    Failure::config(
        "run_pool_state",
        "The run's pool worktree state could not be updated.",
    )
}
