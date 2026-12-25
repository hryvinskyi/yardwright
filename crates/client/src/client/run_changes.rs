//! What a run changed, told by its machine.

use reqwest::Method;
use serde::Serialize;

use yw_domain::run::RunKey;
use yw_domain::run::changes::RunChanges;

use super::{Client, Empty};
use crate::error::ClientError;

impl Client {
    /// `PUT /v1/runs/{run}/changes`: tells what a run of this member's changed, in place of what was
    /// told before.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no changes; [`ClientError`].
    pub async fn tell_run_changes(
        &self,
        run: &RunKey,
        changes: &RunChanges,
    ) -> Result<(), ClientError> {
        #[derive(Serialize)]
        struct Changes<'a> {
            changes: &'a RunChanges,
        }
        let request = self.request(Method::PUT, &format!("/v1/runs/{run}/changes"));
        let answer = self
            .send_repeatable::<Empty>(request.json(&Changes { changes }))
            .await;
        self.newer_route(answer).map(|Empty {}| ())
    }
}
