//! `yw candidate`: changes that go out together, in the order in which they can be joined. The rules of
//! that order live in `yw-candidate`, and the work with git and the project's commands in `yw-run-local`.

#[cfg(unix)]
mod checking;
#[cfg(unix)]
mod composing;
#[cfg(unix)]
mod following;
#[cfg(unix)]
mod items;
#[cfg(unix)]
mod journal;
#[cfg(unix)]
mod listing;
#[cfg(unix)]
mod notes;
#[cfg(unix)]
mod record;
#[cfg(unix)]
mod removing;
#[cfg(unix)]
mod report;
#[cfg(unix)]
mod shown;
#[cfg(unix)]
mod telling;
#[cfg(unix)]
mod words;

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
            ctx.printer.show(&shown, || {
                let to_check = "Nothing was joined or checked: yw candidate check does that.";
                format!("{}\n{to_check}", shown.text())
            });
            Ok(())
        }
        CandidateCommand::Check(args) => checking::check(args, ctx).await,
        CandidateCommand::List => {
            let checked = listing::Checked::of(&journals(ctx)?);
            ctx.printer.show(&checked, || checked.text());
            Ok(())
        }
        CandidateCommand::Report(args) => {
            let journal = journals(ctx)?.beginning_with(&args.candidate.id)?;
            let record = journal.record()?;
            if args.notes {
                notes::print(&record, ctx);
            } else {
                let report = report::Report::of(&record, &journal);
                ctx.printer.show(&report, || report.text());
            }
            Ok(())
        }
        CandidateCommand::Tell(args) => {
            let journal = journals(ctx)?.beginning_with(&args.id)?;
            telling::tell(&journal.record()?, ctx).await
        }
        CandidateCommand::Remove(args) => removing::remove(&args.id, ctx),
    }
}

/// What is kept of the candidates of the repository that the command was given in.
#[cfg(unix)]
fn journals(ctx: &Context) -> Result<journal::Journals, Failure> {
    journal::Journals::of(&composing::checkout_around(ctx)?, ctx)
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
