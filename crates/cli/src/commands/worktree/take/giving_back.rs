//! Giving back a worktree that did not become ready.

use std::time::Duration;

use yw_client::api::{ReleaseWorktreeRequest, WorktreeRelease};
use yw_client::state::BrokenWorktree;
use yw_domain::worktree::WorktreeName;

use super::tries::{NotReady, Then};
use super::{Ask, Taker};
use crate::commands::worktree::project::ProjectCommands;
use crate::failure::sentence;

impl<P: ProjectCommands> Taker<'_, P> {
    /// Releases the hold of a worktree that did not become ready, sets it aside when it is broken,
    /// and says so. This machine's record of the holder stays while the server keeps the hold: it says
    /// that the worktree is still to be made ready for them.
    pub(super) async fn give_back(&self, ask: &Ask, name: &WorktreeName, not_ready: &NotReady) {
        let files = self.pool.files();
        if not_ready.then == Then::SetAside {
            let broken = BrokenWorktree {
                at: self.clock.now(),
                reason: sentence(&not_ready.reason),
            };
            if let Err(error) = files.mark_broken(name, &broken) {
                tracing::debug!(error = %error, "a worktree could not be set aside");
            }
        }
        let release = ReleaseWorktreeRequest {
            session_id: ask.session,
            machine: self.machine.clone(),
            pool: self.pool.id().clone(),
            release: WorktreeRelease::Holder {
                holder_session: ask.session,
                agent: ask.agent.clone(),
            },
        };
        let is_released = match self.client.release_worktree(&release).await {
            Ok(_) => true,
            Err(error) => {
                tracing::debug!(
                    code = error.code(),
                    "a worktree that did not become ready was not released"
                );
                error.code() == "worktree_not_held"
            }
        };
        let is_recorded = files
            .hold(name)
            .is_some_and(|record| record.is_of(ask.session, ask.agent.as_ref()));
        if is_released && is_recorded {
            let lock = self.pool.lock(name, Duration::ZERO).await;
            if let Err(error) = self.pool.forget_hold(name, self.notes) {
                tracing::debug!(error = %error, "a worktree's holder could not be forgotten");
            }
            if let Ok(Some(_lock)) = lock
                && let Err(error) = files.mark_free(name, self.clock.now())
            {
                tracing::debug!(error = %error, "a worktree's release could not be recorded");
            }
        }
        let aside = if not_ready.then == Then::SetAside {
            format!(" It is set aside until yw worktree prepare {name} succeeds.")
        } else {
            String::new()
        };
        (self.notes)(&format!(
            "{name} could not be used: {}.{aside}",
            not_ready.reason.trim_end_matches('.')
        ));
    }
}
