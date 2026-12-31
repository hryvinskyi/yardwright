//! The sign of life that a run at work gives of its hold, and what ends the run when the hold is lost.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use yw_agent_host::ports::Clock;
use yw_client::api::{BeatWorktreesRequest, WorktreeBeat};
use yw_client::branch::top_branch;
use yw_client::state::BeatBy;
use yw_client::{Client, ClientError, ClientOptions};

use super::super::closed::Closed;
use super::super::journal::Journal;
use super::{Lease, holds, local_state};
use crate::commands::worktree::pool::Pool;
use crate::context::{Connection, Context};
use crate::failure::Failure;
use crate::guard::SystemClock;

const BEAT_EVERY: Duration = Duration::from_secs(30);
/// The next try after one the server did not hear.
const BEAT_AGAIN: Duration = Duration::from_secs(5);
/// How long a run works on while the server hears nothing of it. The server keeps a session's hold
/// for hours, and nobody else on this machine takes the worktree meanwhile, because the hold's own
/// record here is checked at every beat. The time a machine sleeps does not count.
pub(in super::super) const UNHEARD_LIMIT: Duration = Duration::from_secs(30 * 60);
const BEAT_LIMIT: Duration = Duration::from_secs(5);

/// Why a beat did not confirm the hold.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Missed {
    /// The server gave no answer of its own, which says nothing of the hold.
    Unheard(&'static str),
    /// The worktree may not be this run's any more.
    Lost(&'static str),
    /// The project takes no changes, and so no beat.
    Closed(Closed),
}

impl Lease {
    /// Gives the signs of life until the answer is dropped. A run that `has_work` names the branch of its
    /// worktree with them.
    pub(in super::super) fn watch(
        &self,
        connection: &Connection,
        ctx: &Context,
        stop: Arc<AtomicBool>,
        journal: &Journal,
        has_work: bool,
        unheard_limit: Duration,
    ) -> Result<Watch, Failure> {
        let pool = self.connected_pool(connection, ctx)?;
        self.check_pool(&pool)?;
        let held = Held {
            lease: self.clone(),
            pool,
            client: connection
                .client
                .separate(ClientOptions::default())
                .map_err(|error| connection.failed(error))?,
            has_work,
        };
        let (done, done_rx) = mpsc::channel();
        let journal = journal.clone();
        let thread = thread::Builder::new()
            .name("yw-pool-heartbeat".to_owned())
            .spawn(move || {
                let note = |text: &str| journal.note(text);
                match held.watch_until_done(&stop, &done_rx, unheard_limit, &note) {
                    Ok(()) => {}
                    Err(Missed::Closed(closed)) => closed.stops(&stop, &journal),
                    Err(Missed::Unheard(reason) | Missed::Lost(reason)) => {
                        if !stop.swap(true, Ordering::AcqRel) {
                            journal.note(&format!("stop_lease {reason}"));
                        }
                    }
                }
            })
            .map_err(local_state)?;
        Ok(Watch {
            done,
            thread: Some(thread),
        })
    }
}

/// A lease as the thread that watches over it has it.
struct Held {
    lease: Lease,
    pool: Pool,
    client: Client,
    has_work: bool,
}

impl Held {
    fn watch_until_done(
        &self,
        stop: &AtomicBool,
        done: &Receiver<()>,
        unheard_limit: Duration,
        note: &dyn Fn(&str),
    ) -> Result<(), Missed> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| Missed::Lost("heartbeat_runtime_failed"))?;
        let mut unheard_since = None;
        while !stop.load(Ordering::Acquire) && done.try_recv().is_err() {
            let beat = runtime
                .block_on(async { tokio::time::timeout(BEAT_LIMIT, self.beat()).await })
                .unwrap_or(Err(Missed::Unheard("heartbeat_timeout")));
            let next = match beat {
                Ok(()) => {
                    if unheard_since.take().is_some() {
                        note("lease_heard");
                    }
                    BEAT_EVERY
                }
                Err(missed @ (Missed::Lost(_) | Missed::Closed(_))) => return Err(missed),
                Err(Missed::Unheard(reason)) => {
                    if unheard_since.is_none() {
                        note(&format!("lease_unheard {reason}"));
                    }
                    if unheard_since.get_or_insert_with(Instant::now).elapsed() >= unheard_limit {
                        return Err(Missed::Unheard(reason));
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

    async fn beat(&self) -> Result<(), Missed> {
        let Self {
            lease,
            pool,
            client,
            has_work,
        } = self;
        lease
            .check_pool(pool)
            .map_err(|_| Missed::Lost("local_hold_invalid"))?;
        let held = holds(client, &lease.machine, &lease.pool)
            .await
            .map_err(|error| heartbeat_error(&error, "hold_lookup_failed"))?;
        if !held.iter().any(|hold| lease.remote_hold(hold)) {
            return Err(Missed::Lost("remote_hold_missing"));
        }
        let seen_at = SystemClock.now();
        let request = BeatWorktreesRequest {
            session_id: lease.session,
            machine: lease.machine.clone(),
            pool: lease.pool.clone(),
            repo: Some(pool.checkout().named_repo()),
            beats: vec![WorktreeBeat {
                worktree: lease.worktree.clone(),
                holder_session: lease.session,
                agent: None,
                seen_at,
                branch: has_work.then(|| top_branch(&lease.path)).flatten(),
            }],
        };
        let answer = client
            .beat_worktrees(&request)
            .await
            .map_err(|error| heartbeat_error(&error, "heartbeat_request_failed"))?;
        if !answer.kept.iter().any(|hold| {
            hold.worktree == lease.worktree
                && hold.holder_session == lease.session
                && hold.agent.is_none()
                && hold.item == Some(lease.item)
        }) {
            return Err(Missed::Lost("heartbeat_not_kept"));
        }
        lease
            .check_pool(pool)
            .map_err(|_| Missed::Lost("local_hold_changed"))?;
        let holder = BeatBy {
            session_id: lease.session,
            agent: None,
        };
        pool.files()
            .touch_beat(&lease.worktree, seen_at, Some(&holder))
            .map_err(|_| Missed::Lost("local_beat_write_failed"))
    }
}

// Do not put remote messages, URLs or local paths into the activity log.
fn heartbeat_error(error: &ClientError, fallback: &'static str) -> Missed {
    if let Some(closed) = Closed::of(error) {
        return Missed::Closed(closed);
    }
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

pub(in super::super) struct Watch {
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
