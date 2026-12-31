//! `yw candidate`: changes that go out together, in the order in which they can be joined. The rules of
//! that order live in `yw-candidate`, and the work with git and the project's commands in `yw-run-local`.

#[cfg(unix)]
mod composing;
#[cfg(unix)]
mod items;
#[cfg(unix)]
mod shown;

use crate::cli::CandidateCommand;
use crate::context::Context;
use crate::failure::Failure;

/// Runs `yw candidate`.
///
/// # Errors
/// The [`Failure`] that stopped it.
#[cfg(unix)]
pub async fn run(command: CandidateCommand, ctx: &Context) -> Result<(), Failure> {
    match command {
        CandidateCommand::Show(args) => {
            let composed = composing::compose(args, ctx).await?;
            let shown = shown::ShownCandidate::of(&composed);
            ctx.printer.show(&shown, || shown.text());
            Ok(())
        }
    }
}

/// Runs `yw candidate`.
///
/// # Errors
/// Always: a [`Failure`] that says where it works.
#[cfg(not(unix))]
pub async fn run(_command: CandidateCommand, _ctx: &Context) -> Result<(), Failure> {
    Err(Failure::config(
        "unsupported",
        "yw candidate works on macOS and Linux.",
    ))
}
