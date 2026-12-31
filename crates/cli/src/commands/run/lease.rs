//! A run's exclusive use of a prepared worktree of the checkout's pool.

mod watch;

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use yw_agent_host::ports::Clock;
use yw_client::api::{OwnWorktreeHold, WorktreeRelease};
use yw_client::checkout::Checkout;
use yw_client::git_dirs::GitDirs;
use yw_client::paths::same_dir;
use yw_client::state::WorktreeHoldRecord;
use yw_client::{Client, ClientError};
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::report::MachineId;
use yw_domain::slot::Purpose;
use yw_domain::worktree::{PoolId, WorktreeName};
use yw_run::RunKey;
use yw_run_local::{TreeError, Trees};

use super::unfinished_copies::UnfinishedCopies;
use crate::commands::worktree::pool::Pool;
use crate::commands::worktree::project::ShellCommands;
use crate::commands::worktree::rescue::Author;
use crate::commands::worktree::take::{Ask, Taker};
use crate::commands::worktree::{machine, release_hold, took};
use crate::context::{Connection, Context};
use crate::failure::Failure;
use crate::guard::SystemClock;

pub(super) use watch::{UNHEARD_LIMIT, Watch};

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
        let (taken, pool) = match before_deadline(deadline, taker.take_prepared(&ask)).await? {
            Ok((taken, by_then)) => (Ok(taken), by_then),
            Err(error) => (Err(error), pool),
        };
        let taken = took(connection, taken)?;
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
                pool.forget_hold(&self.worktree, &|text| ctx.printer.warn(text))
                    .map_err(local_state)?;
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
        release_session(connection, &pool, self.machine.clone(), self.session, ctx).await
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

    /// Removes from the slot what a run that was killed there had copied into it, before a run that copies
    /// nothing itself works in it.
    ///
    /// # Errors
    /// The refusal that names the slot to the person at the machine, when some of that is still there.
    pub(super) fn clear_for_a_run_without_copies(&self, trees: &Trees) -> Result<(), Failure> {
        trees
            .clear_since_copying(&self.path)
            .map_err(|error| still_there(&self.path, &error))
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
        release_session(connection, &pool, machine, session, ctx).await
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
    if pool.project() == connection.key {
        Ok(())
    } else {
        Err(lease_lost())
    }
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
    ctx: &Context,
) -> Result<(), Failure> {
    let printer = ctx.printer;
    let tell = |text: &str| printer.warn(text);
    let release = WorktreeRelease::Holder {
        holder_session: session,
        agent: None,
    };
    match release_hold(connection, pool, machine, session, release, &tell).await {
        Ok(_) => Ok(()),
        Err(error) if error.code == "worktree_not_held" => Ok(()),
        Err(error) => Err(error),
    }
}

/// The holds on `pool` of `machine` that the server knows.
///
/// # Errors
/// The client's error.
pub(super) async fn holds(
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

/// That a private file may still be in the worktree at `path`, which a run was to work in.
fn still_there(path: &Path, error: &TreeError) -> Failure {
    let why = |tree: &str, error: &str| {
        format!(
            "No work was begun in {tree}: another run copied files into it, and they could not be removed: {error}. Remove them and try again."
        )
    };
    let tree = format!("the pool worktree {}", path.display());
    Failure::refused("run_copies_left", why(&tree, &error.to_string()))
        .telling(why("its pool worktree", &error.diagnostic()))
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
