//! The code of a fork, which stays that however many runs begin from each other's work. A run that begins from
//! work with such code works with it too: it gets no private file of the checkout, and begins only once its
//! person agreed to that code for this run.

use time::OffsetDateTime;

use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::start_point::PullWay;
use yw_run::{ForgeBranch, PullRequest, RunKey};

use super::super::super::journal::Journal;
use super::super::super::journal::record::{Beginning, Destination, PullThen, Record};
use super::super::branch_names::Named;
use super::super::told_apart::quoted;
use crate::failure::Failure;

/// Its person did not agree that the code of a fork runs here once more.
const OF_A_FORK: &str = "run_from_fork";

/// The runs of this machine that worked with the code of a fork. The forge does not tell what they left from
/// the work of any other run: it is in the repository.
#[derive(Debug, Default)]
pub(in super::super) struct ForkRuns(Vec<ForkRun>);

#[derive(Debug)]
struct ForkRun {
    run: RunKey,
    /// The run with such code that it got it from; none where it began from the fork itself.
    from: Option<RunKey>,
    /// The pull request that shows its work.
    pull: Option<PrRef>,
    /// The repository and the branch that hold its work; none once a later run without such code has the name
    /// of that branch in the same clone.
    branch: Option<(String, BranchName)>,
}

impl ForkRuns {
    /// Those in `journals`, as far as they can be read.
    pub(in super::super) fn of(journals: &[Journal]) -> Self {
        let read = |journal: &Journal| Some((journal.read().ok()?, journal.started_at()));
        Self::among(&journals.iter().filter_map(read).collect::<Vec<_>>())
    }

    /// Those among `runs`, each of which comes with when it began, where that is known.
    fn among(runs: &[(Record, Option<OffsetDateTime>)]) -> Self {
        // Where nobody can say which of two was first, the code is rather asked about than let in.
        let is_free_since = |fork: &Record, began: Option<OffsetDateTime>| {
            let branch = branch_of(fork);
            Named::of(fork, || began).is_some_and(|its_own| {
                runs.iter().any(|(other, began)| {
                    !other.works_with_fork_code()
                        && branch_of(other) == branch
                        && Named::of(other, || *began).is_some_and(|named| {
                            named.is_later_than(&its_own) == Some(true)
                                && named.is_that_of(&its_own)
                        })
                })
            })
        };
        let with_fork_code = runs.iter().filter(|(run, _)| run.works_with_fork_code());
        let known = with_fork_code.map(|(record, began)| {
            // One that went on in a pull request and showed nothing left there what was there before.
            let holds_its_work = record.begins_in().is_none() || record.is_published();
            let branch = branch_of(record).filter(|_| holds_its_work);
            ForkRun {
                run: record.progress.run.key().clone(),
                from: record.fork_run().cloned(),
                pull: record.published().map(|(_, pull)| pull.clone()),
                branch: branch.filter(|_| !is_free_since(record, *began)),
            }
        });
        Self(known.collect())
    }

    /// The one whose work is on `branch` of `repository`; none for the branch of anybody else.
    pub(super) fn on(&self, repository: &str, branch: &str) -> Option<&RunKey> {
        let its_own = self.0.iter().find(|fork| {
            let there = fork.branch.as_ref();
            there.is_some_and(|(its_own, name)| {
                its_own.eq_ignore_ascii_case(repository) && name.as_str() == branch
            })
        });
        its_own.map(|fork| &fork.run)
    }

    /// The one whose work a run would get that begins from `pull`: it published that, or its work is on one of
    /// the two branches.
    pub(super) fn behind(&self, pull: &PullRequest) -> Option<&RunKey> {
        let published = |fork: &&ForkRun| fork.pull.as_ref() == Some(&pull.reference);
        let on = |branch: &ForgeBranch| match branch {
            ForgeBranch::Named(name) => self.on(pull.reference.repo_path(), name.as_str()),
            ForgeBranch::Unfit(_) => None,
        };
        let by = self.0.iter().find(published).map(|fork| &fork.run);
        let shown = || on(&pull.head).filter(|_| !pull.is_from_a_fork());
        by.or_else(shown).or_else(|| on(&pull.base))
    }

    /// Whether the run in `record` began from the work of `run`, or from work that came of that.
    fn has_led_to(&self, run: &RunKey, record: &Record) -> bool {
        let mut from = record.fork_run();
        for _ in 0..=self.0.len() {
            let Some(source) = from else {
                return false;
            };
            if source == run {
                return true;
            }
            let source = self.0.iter().find(|fork| fork.run == *source);
            from = source.and_then(|fork| fork.from.as_ref());
        }
        false
    }
}

/// The repository that the work of a run goes to, and its branch there.
fn branch_of(record: &Record) -> Option<(String, BranchName)> {
    let to = record.destination.as_ref()?;
    Some((to.repository.clone(), record.place()?.branch.clone()))
}

/// The run that left the code of a fork on the branch `to`, which is the base of a run of `item` with this
/// `beginning`; none where no run did. Nobody agrees to such code by the name of a branch, so whether they did
/// `is_agreed`.
///
/// # Errors
/// The refusal that names the run which left it there, and the command by which its person agrees.
pub(super) fn in_the_base<'a>(
    to: &Destination,
    fork_runs: &'a ForkRuns,
    beginning: Option<&Beginning>,
    is_agreed: bool,
    item: ItemId,
) -> Result<Option<&'a RunKey>, Failure> {
    let Destination { repository, base } = to;
    let left_there = fork_runs.on(repository, base);
    let Some(run) = left_there.filter(|_| !is_agreed) else {
        return Ok(left_there);
    };
    let options = match beginning {
        Some(Beginning::Pull(then)) => by_command(then),
        Some(Beginning::Run(then)) => format!("--from {}", then.run),
        None => format!("--base {}", quoted(base)),
    };
    let why = format!(
        "No run was started: its base {base} holds the work of run {run}, which worked with the code of a fork, and you did not agree that such code runs on this machine for this run too. Once you do, start it in a terminal: yw run {item} {options} --run-fork-code. yw run --help says what you agree to. Or choose another base."
    );
    Err(Failure::refused(OF_A_FORK, why))
}

/// Whether the run in `record` gets no other code of a fork than it works with when its pull request goes into
/// the branch `to`.
///
/// # Errors
/// The refusal that names the run which left such code there, and how a new run begins from that.
pub(in super::super) fn may_go_onto(
    to: &BranchName,
    record: &Record,
    fork_runs: &ForkRuns,
) -> Result<(), Failure> {
    let repository = record.destination.as_ref().map(|its| &its.repository);
    let there = repository.and_then(|repository| fork_runs.on(repository, to.as_str()));
    let Some(run) = there.filter(|run| !fork_runs.has_led_to(run, record)) else {
        return Ok(());
    };
    let (key, base) = (record.progress.run.key(), quoted(to.as_str()));
    let why = format!(
        "The pull request of run {key} stays as it is: {to} holds the work of run {run}, which worked with the code of a fork, and a run gets such code only when it begins with your consent. Choose another base. Or have a run of another item begin there by yw run <ITEM> --base {base} --run-fork-code; yw run --help says what you agree to."
    );
    Err(Failure::refused(OF_A_FORK, why))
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
            let start = format!("{}: it holds the work of run {run}, which", then.asked.pr);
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
