//! The code of a fork, which stays that however many runs begin from each other's work. A run that begins from
//! work with such code works with it too: it gets no private file of the checkout, and begins only once its
//! person agreed to that code for this run.

use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::start_point::PullWay;
use yw_run::{ForgeBranch, PullRequest, RunKey};

use super::super::super::journal::Journal;
use super::super::super::journal::record::{AgreedCode, BaseBranch, Beginning, PullThen, Record};
use super::super::branch_names::Named;
use super::super::gone_back::or_beside_by_consent;
use super::super::told_apart::quoted;
use crate::failure::Failure;

/// What a person is told who agreed to the code of a fork where no journal tells of any.
const UNKNOWN_CODE: &str = "yw knows of no code of a fork there. As you agreed to such code, the run gets no private file of the checkout, and whoever begins from its work is asked again.";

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
    /// The repository, where that is known, and the branch that hold its work; none once a later run has the
    /// name of that branch.
    branch: Option<(Option<String>, BranchName)>,
    /// The commits with which it got that code. They are below all that it put on a branch.
    got_it_with: Vec<CommitSha>,
}

/// A run that worked with the code of a fork, and what tells which of two such runs had a branch last.
struct Known {
    fork: ForkRun,
    /// Whether the branch is its own. One that went on in the pull request of another run has that one's.
    is_its_own: bool,
    since: Option<OffsetDateTime>,
}

impl ForkRuns {
    /// Those in `journals`, as far as they can be read.
    pub(in super::super) fn of(journals: &[Journal]) -> Self {
        let read = |journal: &Journal| Some((journal.read().ok()?, journal.started_at()));
        Self::among(&journals.iter().filter_map(read).collect::<Vec<_>>())
    }

    /// Those among `runs`, each of which comes with when it began, where that is known. The one that had its
    /// branch last comes last.
    fn among(runs: &[(Record, Option<OffsetDateTime>)]) -> Self {
        let with_fork_code = runs.iter().filter(|(run, _)| run.works_with_fork_code());
        let known = with_fork_code.map(|(record, began)| {
            let named = Named::of(record, || *began);
            // One that went on in a pull request and showed nothing left there what was there before.
            let holds_its_work = record.begins_in().is_none() || record.is_published();
            let has_it_still = |named: &Named| holds_its_work && !is_passed_on(record, named, runs);
            let has_it = named.as_ref().is_some_and(has_it_still);
            Known {
                is_its_own: named.as_ref().is_some_and(|named| named.is_its_own),
                since: named.and_then(|named| named.at),
                fork: ForkRun {
                    run: record.progress.run.key().clone(),
                    from: record.fork_run().cloned(),
                    pull: record.published().map(|(_, pull)| pull.clone()),
                    branch: branch_of(record).filter(|_| has_it),
                    got_it_with: record.got_fork_code_with().cloned().collect(),
                },
            }
        });
        let mut known: Vec<_> = known.collect();
        known.sort_by_key(|run| (run.is_its_own, run.since));
        Self(known.into_iter().map(|run| run.fork).collect())
    }

    /// The commits with which the code of a fork came to any of them.
    pub(in super::super) fn commits(&self) -> Vec<CommitSha> {
        let commits = self.0.iter().flat_map(|fork| &fork.got_it_with);
        commits.cloned().collect()
    }

    /// The one whose work is on `branch` of `repository`, or can be, as one of the two repositories is not
    /// known; none for the branch of anybody else.
    pub(super) fn on(&self, repository: Option<&str>, branch: &str) -> Option<&RunKey> {
        let its_own = self.0.iter().rfind(|fork| {
            let there = fork.branch.as_ref();
            there.is_some_and(|there| can_be(there, repository, branch))
        });
        its_own.map(|fork| &fork.run)
    }

    /// The one whose work a run would get that begins from `pull`: it is shown there, or it is on the branch that
    /// this goes into.
    pub(super) fn behind(&self, pull: &PullRequest) -> Option<&RunKey> {
        self.shown_in(pull)
            .or_else(|| self.on_branch(pull, &pull.base))
    }

    /// The one whose work `pull` shows: it published that, or its work is on the branch of it.
    pub(super) fn shown_in(&self, pull: &PullRequest) -> Option<&RunKey> {
        let published = |fork: &&ForkRun| fork.pull.as_ref() == Some(&pull.reference);
        let by = self.0.iter().rfind(published).map(|fork| &fork.run);
        let on_its_own = || self.on_branch(pull, &pull.head);
        by.or_else(|| on_its_own().filter(|_| !pull.is_from_a_fork()))
    }

    /// The one whose work is on this `branch` of the repository of `pull`.
    fn on_branch(&self, pull: &PullRequest, branch: &ForgeBranch) -> Option<&RunKey> {
        match branch {
            ForgeBranch::Named(name) => self.on(Some(pull.reference.repo_path()), name.as_str()),
            ForgeBranch::Unfit(_) => None,
        }
    }

    /// Whether what a run got from the work of another one, `from`, is that of `run` or came of it.
    fn has_led_to<'a>(&'a self, run: &RunKey, mut from: Option<&'a RunKey>) -> bool {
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

/// Whether a later run among `runs` has the name that the branch of the run in `record` had, which is `named`.
/// It has it at the remote once it published there, which it could not while the branch of the one before was
/// there. In its own clone it got the name only where it was free; in another one that branch can still be.
/// Where nobody can say which of the two was first, the code is rather asked about than let in.
fn is_passed_on(record: &Record, named: &Named, runs: &[(Record, Option<OffsetDateTime>)]) -> bool {
    let branch = branch_of(record);
    let has_its_name = |other: &Record| {
        let both = branch.as_ref().zip(branch_of(other));
        both.is_some_and(|(its_own, (repository, name))| {
            can_be(its_own, repository.as_deref(), name.as_str())
        })
    };
    runs.iter().any(|(other, began)| {
        has_its_name(other)
            && Named::of(other, || *began).is_some_and(|later| {
                other.is_published()
                    && later.is_later_than(named) == Some(true)
                    && later.is_that_of(named)
                    && (later.shares_a_clone_with(named) || named.is_gone())
            })
    })
}

/// Whether the branch `one` is the one called `name` in this `repository`, or can be, as one of the two repositories
/// is not known.
fn can_be(one: &(Option<String>, BranchName), repository: Option<&str>, name: &str) -> bool {
    let known = one.0.as_deref().zip(repository);
    let is_same = |(one, other): (&str, &str)| one.eq_ignore_ascii_case(other);
    one.1.as_str() == name && known.is_none_or(is_same)
}

/// The repository that the work of a run goes to, where that is known, and its branch there.
fn branch_of(record: &Record) -> Option<(Option<String>, BranchName)> {
    let to = record.destination.as_ref();
    let repository = to.map(|to| to.repository.clone());
    Some((repository, record.place()?.branch.clone()))
}

/// The code of a fork that a run of `item` with this `beginning` works with beside what that tells of, on this
/// `base`: a run left it there, or its person agreed to such code and no journal tells of any. None where
/// all that is known of comes with the beginning, and where nobody knows of any or agreed to it. Nobody agrees to
/// such code by the name of a branch or by what a pull request shows, so whether they did `is_agreed`.
///
/// # Errors
/// The refusal that names the run which left it there, and the command by which its person agrees.
pub(super) fn agreed_beside(
    base: &BaseBranch,
    fork_runs: &ForkRuns,
    beginning: Option<&Beginning>,
    is_agreed: bool,
    item: ItemId,
) -> Result<Option<AgreedCode>, Failure> {
    let BaseBranch { repository, name } = base;
    let from = beginning.and_then(Beginning::fork_run);
    let there = fork_runs.on(repository.as_deref(), name);
    let Some(run) = there.filter(|run| !fork_runs.has_led_to(run, from)) else {
        let pull = beginning.and_then(Beginning::pull);
        let is_agreed = is_agreed || pull.is_some_and(|then| then.asked.agreed.fork_code);
        let comes_with_it = beginning.is_some_and(Beginning::has_fork_code);
        let base = name.clone();
        return Ok((is_agreed && !comes_with_it).then_some(AgreedCode { base, run: None }));
    };
    if is_agreed {
        let (base, run) = (name.clone(), Some(run.clone()));
        return Ok(Some(AgreedCode { base, run }));
    }
    let options = begins_by(beginning, name);
    let why = format!(
        "No run was started: its base {name} holds the work of run {run}, which worked with the code of a fork, and you did not agree that such code runs on this machine for this run too. Once you do, start it in a terminal: yw run {item} {options} --run-fork-code. yw run --help says what you agree to. Or choose another base."
    );
    Err(Failure::refused(OF_A_FORK, why))
}

/// Whether who agreed to the code of a fork for a run with this `beginning` agreed to all such code that its base
/// gets. They did where they named the base alone, or a run without such code. A pull request, and the work of a
/// run with such code, they agreed to as it was then.
const fn covers_its_base(beginning: Option<&Beginning>) -> bool {
    match beginning {
        None => true,
        Some(Beginning::Run(then)) => !then.fork_code,
        Some(Beginning::Pull(_)) => false,
    }
}

/// What the person of the run in `record` is told of the consent they gave for what is beside the place that it
/// begins from; none where they gave no such consent.
pub(super) fn told_of_consent(record: &Record) -> Option<String> {
    let AgreedCode { base, run } = record.agreed_fork_code.as_ref()?;
    let Some(run) = run else {
        return Some(UNKNOWN_CODE.to_owned());
    };
    let later = if covers_its_base(record.beginning.as_ref()) {
        "and such code that the base gets later"
    } else {
        "and no such code that the base gets later"
    };
    Some(format!(
        "The base {base} holds the work of run {run}, which worked with the code of a fork. Your consent covers that work too, {later}."
    ))
}

/// How a command begins a run with this `beginning`, or from its `base` where it has none.
fn begins_by(beginning: Option<&Beginning>, base: &str) -> String {
    match beginning {
        Some(Beginning::Pull(then)) => by_command(then),
        Some(Beginning::Run(then)) => format!("--from {}", then.run),
        None => format!("--base {}", quoted(base)),
    }
}

/// Whether the run in `record` may take what its base holds by now. It gets no code of a fork that came there
/// after it began and that its person did not agree to.
///
/// # Errors
/// The refusal that names the run which left such code there, and what its person can do.
pub(in super::super) fn may_take_its_base(
    record: &Record,
    journal: &Journal,
) -> Result<(), Failure> {
    gets_what_is_agreed(record, &ForkRuns::of(&journal.beside()))
}

/// Whether all that the `fork_runs` left in the base of the run in `record` is agreed to.
fn gets_what_is_agreed(record: &Record, fork_runs: &ForkRuns) -> Result<(), Failure> {
    let Some((base, by)) = not_agreed_to(record, fork_runs) else {
        return Ok(());
    };
    let run = &record.progress.run;
    let (key, item) = (run.key(), run.item());
    let instead = if record.shown_in().is_some() {
        format!("Give its pull request another base: yw run retarget {key} --base <BRANCH>.")
    } else {
        let options = if run.workplace().is_some() {
            format!("--from {key}")
        } else {
            begins_by(record.beginning.as_ref(), &base)
        };
        format!(
            "Once you agree to such code, start another run in a terminal: yw run {item} {options} --run-fork-code. yw run --help says what you agree to."
        )
    };
    let why = format!(
        "Run {key} does not go on: its base {base} holds the work of run {by} by now, which worked with the code of a fork, and you did not agree to that when the run began. {instead}"
    );
    Err(Failure::refused(OF_A_FORK, why))
}

/// Whether the pull request of the run in `record`, which shows more than the run published, can have got no code
/// of a fork from its base that is not agreed to.
///
/// # Errors
/// The refusal that names the run which left such code there, and how the work goes on without this run.
pub(in super::super) fn shows_what_is_agreed(
    record: &Record,
    fork_runs: &ForkRuns,
) -> Result<(), Failure> {
    let Some((base, by)) = not_agreed_to(record, fork_runs) else {
        return Ok(());
    };
    let (key, anew) = (record.progress.run.key(), or_beside_by_consent(record));
    let why = format!(
        "Run {key} does not go on: its base {base} holds the work of run {by} by now, which worked with the code of a fork, and its pull request shows more than the run published, which may be that. You did not agree to such code when the run began, and another base does not take it out again. Go on there by hand{anew}."
    );
    Err(Failure::refused(OF_A_FORK, why))
}

/// The base of the run in `record`, and the one of the `fork_runs` that left work there which its person did not
/// agree to: none where they agreed to all that the base gets, and where the run has that work already.
fn not_agreed_to<'a>(record: &Record, fork_runs: &'a ForkRuns) -> Option<(String, &'a RunKey)> {
    let BaseBranch {
        repository,
        name: base,
    } = record.base_branch()?;
    let agreed = record.agreed_fork_code.as_ref();
    let is_covered = covers_its_base(record.beginning.as_ref())
        && agreed.is_some_and(|agreed| agreed.base == base);
    let by = fork_runs
        .on(repository.as_deref(), &base)
        .filter(|_| !is_covered)?;
    let agreed = agreed.and_then(|agreed| agreed.run.as_ref());
    let has_it = |from: Option<&RunKey>| fork_runs.has_led_to(by, from);
    (!has_it(record.fork_run()) && !has_it(agreed)).then_some((base, by))
}

/// Whether the branch `to`, which the pull request of the run in `record` is to go into, holds the code of a
/// fork that the run works with; it gets no other.
///
/// # Errors
/// The refusal that names the run which left such code there, and how a new run begins from that.
pub(in super::super) fn may_go_onto(
    to: &BranchName,
    record: &Record,
    fork_runs: &ForkRuns,
) -> Result<bool, Failure> {
    let repository = record
        .destination
        .as_ref()
        .map(|its| its.repository.as_str());
    let there = fork_runs.on(repository, to.as_str());
    let Some(run) = there.filter(|run| !fork_runs.has_led_to(run, record.fork_run())) else {
        return Ok(there.is_some());
    };
    let (key, base) = (record.progress.run.key(), quoted(to.as_str()));
    let why = format!(
        "The pull request of run {key} stays as it is: {to} holds the work of run {run}, which worked with the code of a fork, and a run gets such code only when it begins with your consent. Choose another base. Or have a run of another item begin there by yw run <ITEM> --base {base} --run-fork-code; yw run --help says what you agree to."
    );
    Err(Failure::refused(OF_A_FORK, why))
}

/// Whether a run of `item` may have this `beginning` as far as the code of a fork goes that another run worked
/// with: it `is_agreed` for this run. A pull request that is itself from a fork is judged with all else that is
/// known of it.
///
/// # Errors
/// The refusal that names the run which worked with that code, and the command by which its person agrees.
pub(super) fn agreed_to(
    beginning: &Beginning,
    is_agreed: bool,
    item: ItemId,
) -> Result<(), Failure> {
    if is_agreed {
        return Ok(());
    }
    let (start, options) = match beginning {
        Beginning::Pull(then) => {
            let Some(run) = &then.fork_run else {
                return Ok(());
            };
            let start = format!("{}: it holds the work of run {run}, which", then.asked.pr);
            (start, by_command(then))
        }
        Beginning::Run(then) => {
            if !then.fork_code {
                return Ok(());
            }
            let run = &then.run;
            (format!("run {run}: it"), format!("--from {run}"))
        }
    };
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
