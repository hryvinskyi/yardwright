//! The code of a fork, which stays that however many runs begin from each other's work. A run that begins from
//! work with such code works with it too: it gets no private file of the checkout, and begins only once its
//! person agreed to that code for this run.

use yw_domain::ids::ItemId;
use yw_domain::review::PrRef;
use yw_domain::run::start_point::PullWay;
use yw_run::RunKey;

use super::super::super::journal::record::{Beginning, PullThen, Record};
use crate::failure::Failure;

/// Its person did not agree that the code of a fork runs here once more.
const OF_A_FORK: &str = "run_from_fork";

/// The runs of this machine that worked with the code of a fork and published it in a pull request, each with
/// that. The forge does not tell such a pull request from any other: its branch is in the repository.
#[derive(Debug, Default)]
pub(super) struct ForkRuns(Vec<(PrRef, RunKey)>);

impl ForkRuns {
    /// Those among `records`.
    pub(super) fn among(records: impl IntoIterator<Item = Record>) -> Self {
        let with_fork_code = records.into_iter().filter(Record::works_with_fork_code);
        let published = with_fork_code.filter_map(|record| {
            let (_, pull) = record.published()?;
            Some((pull.clone(), record.progress.run.key().clone()))
        });
        Self(published.collect())
    }

    /// The one that published `pull`; none for the pull request of anybody else.
    pub(super) fn that_published(&self, pull: &PrRef) -> Option<&RunKey> {
        let published = self.0.iter().find(|(its_own, _)| its_own == pull);
        published.map(|(_, run)| run)
    }
}

/// Whether a run of `item` may have this `beginning` as far as the code of a fork goes that another run worked
/// with. What a pull request says is agreed to with it, and `is_agreed` is for the work of a run. A pull request
/// that is itself from a fork is judged with all else that is known of it.
///
/// # Errors
/// The refusal that names the run which worked with that code, and the command by which its person agrees.
pub(super) fn agreed_to(
    beginning: &Beginning,
    is_agreed: bool,
    item: ItemId,
) -> Result<(), Failure> {
    let (is_agreed, start, options) = match beginning {
        Beginning::Pull(then) => {
            let Some(run) = &then.fork_run else {
                return Ok(());
            };
            let start = format!("{}: run {run} published it and", then.asked.pr);
            (then.asked.agreed.fork_code, start, by_command(then))
        }
        Beginning::Run(then) => {
            if !then.fork_code {
                return Ok(());
            }
            let run = &then.run;
            (is_agreed, format!("run {run}: it"), format!("--from {run}"))
        }
    };
    if is_agreed {
        return Ok(());
    }
    let why = format!(
        "No run was started from {start} worked with the code of a fork, and you did not agree that such code runs on this machine for this run too. Once you do, start it in a terminal: yw run {item} {options} --run-fork-code. yw run --help says what you agree to."
    );
    Err(Failure::refused(OF_A_FORK, why))
}

/// How a command begins from the pull request `then` in the same way.
fn by_command(then: &PullThen) -> String {
    let way = match then.asked.way {
        PullWay::Beside => " --beside",
        PullWay::GoOn if then.asked.agreed.their_branch => " --push-to-their-branch",
        PullWay::GoOn => "",
    };
    format!("--pull {}{way}", then.asked.pr.number())
}

#[cfg(test)]
#[path = "fork_code_tests.rs"]
pub(super) mod tests;
