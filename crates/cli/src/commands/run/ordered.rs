//! Runs that an order is about: what was asked in the browser is done as the command of that name does
//! it, and the order is told what came of it.

use yw_run::State;

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::super::listen::Standing;
use super::super::order::{Carrying, Refusal};
use super::super::wording::why;
use super::resume::{Aim, resume};
use super::saved::principal;
use super::stop::stop;
use crate::context::Context;
use crate::failure::{Failure, sentence};

/// Stops the run an order names, as [`stop`] does, and says whether it is stopped.
///
/// # Errors
/// Those of [`stop`].
pub(in crate::commands::run) async fn stop_as_ordered(
    order: &Carrying,
    ctx: &Context,
) -> Result<(), Failure> {
    stop(order.run(), ctx).await?;
    let record = recorded(order, ctx)?;
    order.stopped(record.is_some_and(|record| Standing::of(&record.progress.run).is_stopped()));
    Ok(())
}

/// Has the run an order names go on for this `aim`, as [`resume`] does. When its work did not begin
/// again, the order is told why.
///
/// # Errors
/// Those of [`resume`].
pub(in crate::commands::run) async fn go_on_as_ordered(
    order: &Carrying,
    aim: &Aim,
    ctx: &Context,
) -> Result<(), Failure> {
    resume(order.run(), aim, Some(order), ctx).await?;
    if !order.is_said() {
        match recorded(order, ctx)? {
            Some(record) => match not_gone_on(&record, order.why()) {
                Some(refusal) => order.refused(refusal),
                None => order.begun(),
            },
            None => order.refused(format!(
                "Run {} cannot be read on that machine.",
                order.run()
            )),
        }
    }
    Ok(())
}

/// What is written of the run an order names; none when that cannot be read.
fn recorded(order: &Carrying, ctx: &Context) -> Result<Option<Record>, Failure> {
    let locations = ctx.locations()?;
    let journals = Journal::all_under(locations.state_dir(), order.run(), principal(ctx));
    Ok(journals.iter().find_map(|journal| journal.read().ok()))
}

/// Why a run whose work did not begin again does not go on, `noted` being what was in its way; none
/// for one that waits on its pull request, which has no work to begin.
fn not_gone_on(record: &Record, noted: Option<Refusal>) -> Option<Refusal> {
    let run = &record.progress.run;
    let in_the_way = || noted.or_else(|| why(record).map(|why| sentence(&why).into()));
    let key = run.key();
    match run.state() {
        State::WaitingForCi(_) | State::WaitingForPerson(_) => None,
        State::WaitingForAnswer(_) => {
            Some(format!("Run {key} waits for an answer to its question.").into())
        }
        State::Merged(_)
        | State::Rejected(_)
        | State::Answered
        | State::Failed(_)
        | State::Stopped => {
            Some(in_the_way().unwrap_or_else(|| format!("Run {key} is over.").into()))
        }
        State::Preparing
        | State::Implementing(_)
        | State::Checking
        | State::Reviewing
        | State::Publishing
        | State::Rechecking
        | State::LookingOver => Some(in_the_way().unwrap_or_else(|| {
            format!("Run {key} did not go on; yw run log {key} on that machine shows why.").into()
        })),
    }
}
