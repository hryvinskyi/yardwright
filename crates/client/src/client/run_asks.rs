//! What a member asks of the machine of a run, answered by that machine.

use reqwest::Method;

use yw_domain::ids::RunAskId;
use yw_domain::run::RunKey;
use yw_domain::run::ask::MachineAnswer;

use super::{Client, Empty};
use crate::error::ClientError;

impl Client {
    /// `PUT /v1/runs/{run}/asks/{ask}`: answers what this member asked of the machine of a run of
    /// theirs. Said again, it changes nothing.
    ///
    /// # Errors
    /// [`ClientError`]; the server's `not_found` when nobody waits for the answer any more.
    pub async fn answer_run_ask(
        &self,
        run: &RunKey,
        ask: RunAskId,
        answer: &MachineAnswer,
    ) -> Result<(), ClientError> {
        let request = self.request(Method::PUT, &format!("/v1/runs/{run}/asks/{ask}"));
        let answered = self.send_repeatable::<Empty>(request.json(answer)).await;
        answered.map(|Empty {}| ())
    }
}
