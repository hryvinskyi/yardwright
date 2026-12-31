//! What members ask of the candidates of the checkout, and the processes that are begun for it.

use std::process::Child;
use std::time::SystemTime;

use yw_domain::run::candidates::CandidateWant;
use yw_domain::run::setup::SetupAnswer;

use super::super::super::setup::Told;
use super::Desk;
use crate::commands::candidate::asked::{Heard, Outcome, answered};
use crate::context::Context;

/// The processes that this listener began for candidates. Each goes on when the listener ends.
#[derive(Debug, Default)]
pub(super) struct Begun(Vec<Child>);

impl Begun {
    /// Lets go of those that ended, so that none of them stays behind as a dead process.
    pub(super) fn look(&mut self) {
        self.0
            .retain_mut(|child| matches!(child.try_wait(), Ok(None)));
    }
}

impl Desk {
    /// What the checkout of `ctx` answers to `want`, which the server was asked for at `asked_at`. There is no
    /// answer when nothing can be said yet, and no news when somebody only reads.
    pub(super) async fn candidates(
        &mut self,
        want: CandidateWant,
        asked_at: SystemTime,
        ctx: &Context,
    ) -> Told<Option<SetupAnswer>> {
        let ctx = ctx.clone();
        let heard = Heard {
            want,
            asked_at,
            program: self.runs.program().to_owned(),
        };
        // It reads files, and asks Git.
        let answered = tokio::task::spawn_blocking(move || answered(&heard, &ctx)).await;
        let Outcome {
            answer,
            news,
            begun,
        } = answered
            .inspect_err(|error| tracing::debug!(%error, "nothing was told of the candidates"))
            .unwrap_or_default();
        self.begun.0.extend(begun);
        Told {
            answer: answer.map(|answer| SetupAnswer::Candidates(Box::new(answer))),
            news,
        }
    }
}
