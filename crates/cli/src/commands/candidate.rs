//! `yw candidate`: changes that go out together, in the order in which they can be joined. The rules of
//! that order live in `yw-candidate`, and the work with git and the project's commands in `yw-run-local`.

pub(super) mod asked;
mod checking;
mod checkout;
mod composing;
mod deciding;
mod findings;
mod following;
mod items;
mod journal;
mod left_out;
mod listing;
mod notes;
mod printed;
mod proposed;
mod proposing;
mod publishing;
mod record;
mod release_file;
mod removing;
mod report;
mod reproducing;
mod shown;
mod telling;
#[cfg(test)]
mod testing;
mod words;

use self::asked::carried::done_for;
use crate::cli::CandidateCommand;
use crate::context::Context;
use crate::failure::Failure;

/// Runs `yw candidate`.
///
/// # Errors
/// The [`Failure`] that stopped it.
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
            done_for(args.asked(), ctx, async |_| {
                let journal = journals(ctx)?.beginning_with(&args.candidate.id)?;
                telling::tell(&journal.record()?, ctx).await
            })
            .await
        }
        CandidateCommand::Remove(args) => {
            done_for(args.asked(), ctx, async |_| {
                removing::remove(&args.candidate.id, ctx).await
            })
            .await
        }
        CandidateCommand::Propose(args) => {
            done_for(args.asked(), ctx, async |carrying| {
                let proposal = proposing::propose(&args.candidate.id, ctx).await?;
                if let Some(carrying) = carrying {
                    carrying.makes(proposal);
                }
                Ok(())
            })
            .await
        }
        CandidateCommand::Proposals(args) => proposed::list(args.all, ctx).await,
        CandidateCommand::Proposal(args) => proposed::show(&args.id, ctx).await,
        CandidateCommand::Approve(args) => {
            deciding::approve(&args.candidate.id, args.yes, ctx).await
        }
        CandidateCommand::Decline(args) => {
            deciding::decline(&args.candidate.id, &args.why, ctx).await
        }
        CandidateCommand::Withdraw(args) => {
            deciding::withdraw(&args.candidate.id, args.why.as_ref(), args.yes, ctx).await
        }
        CandidateCommand::Publish(args) => publishing::publish(&args, ctx).await,
    }
}

/// What is kept of the candidates of the repository that the command was given in.
fn journals(ctx: &Context) -> Result<journal::Journals, Failure> {
    journal::Journals::of(&checkout::checkout_around(ctx)?, ctx)
}
