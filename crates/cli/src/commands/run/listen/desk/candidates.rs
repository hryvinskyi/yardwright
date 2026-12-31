//! What members ask of the candidates of the checkout.

use yw_domain::run::candidates::CandidateWant;
use yw_domain::run::setup::SetupAnswer;

use super::super::super::setup::Told;
use super::Desk;
use crate::commands::candidate::asked::answered;
use crate::context::Context;

impl Desk {
    /// What the checkout of `ctx` answers to `want`; `None` when that came to no end. There is no news in it:
    /// whoever is at the terminal is not told that somebody reads.
    pub(super) async fn candidates(
        &self,
        want: CandidateWant,
        ctx: &Context,
    ) -> Option<Told<SetupAnswer>> {
        let ctx = ctx.clone();
        // It reads files.
        let answered = tokio::task::spawn_blocking(move || answered(&want, &ctx)).await;
        answered
            .inspect_err(|error| tracing::debug!(%error, "nothing was told of the candidates"))
            .ok()
            .map(|answer| SetupAnswer::Candidates(Box::new(answer)).into())
    }
}
