//! The worktrees lent to members' sessions and agents.

use reqwest::Method;
use serde::Serialize;

use yw_domain::report::MachineId;

use super::Client;
use crate::api::{
    BeatWorktreesRequest, ForceReleaseWorktreeRequest, ReleaseWorktreeRequest, TakeWorktreeRequest,
    TookWorktree, WorktreeForced, WorktreeReleased, Worktrees, WorktreesBeaten,
};
use crate::error::ClientError;

#[derive(Serialize)]
struct WorktreesQuery<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    machine: Option<&'a MachineId>,
}

impl Client {
    /// `GET /v1/worktrees`: the caller's own worktree pools with a hold — only those on `machine`
    /// when it is named — and every member's holds as the board shows them.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that lends no worktrees; [`ClientError`].
    pub async fn worktrees(&self, machine: Option<&MachineId>) -> Result<Worktrees, ClientError> {
        let request = self
            .request(Method::GET, "/v1/worktrees")
            .query(&WorktreesQuery { machine });
        self.newer_route(self.send(request).await)
    }

    /// `POST /v1/worktrees/take`: the holder's worktree again, else the first of the names nobody
    /// holds, else a busy answer naming each hold. Sent once: a lost answer is asked again by the
    /// caller, and the same holder asking again gets the same worktree.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that lends no worktrees; a
    /// `worktree_names_invalid` refusal; [`ClientError`].
    pub async fn take_worktree(
        &self,
        take: &TakeWorktreeRequest,
    ) -> Result<TookWorktree, ClientError> {
        let request = self.request(Method::POST, "/v1/worktrees/take").json(take);
        self.newer_route(self.send(request).await)
    }

    /// `POST /v1/worktrees/release`: ends a hold of the caller's pool, by worktree or by holder.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that lends no worktrees; a `worktree_not_held`
    /// conflict; [`ClientError`].
    pub async fn release_worktree(
        &self,
        release: &ReleaseWorktreeRequest,
    ) -> Result<WorktreeReleased, ClientError> {
        let request = self
            .request(Method::POST, "/v1/worktrees/release")
            .json(release);
        self.newer_route(self.send(request).await)
    }

    /// `POST /v1/worktrees/beat`: the holders' signs of life. A repeat changes nothing the first
    /// did not, so a lost connection may send it once more.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that lends no worktrees; [`ClientError`].
    pub async fn beat_worktrees(
        &self,
        beats: &BeatWorktreesRequest,
    ) -> Result<WorktreesBeaten, ClientError> {
        let request = self.request(Method::POST, "/v1/worktrees/beat").json(beats);
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `POST /v1/admin/worktrees/force-release`: an admin ends a member's hold of a worktree,
    /// named as the board names it.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that lends no worktrees; a `worktree_not_held`
    /// conflict; [`ClientError`].
    pub async fn force_release_worktree(
        &self,
        force: &ForceReleaseWorktreeRequest,
    ) -> Result<WorktreeForced, ClientError> {
        let request = self
            .request(Method::POST, "/v1/admin/worktrees/force-release")
            .json(force);
        self.newer_route(self.send(request).await)
    }
}
