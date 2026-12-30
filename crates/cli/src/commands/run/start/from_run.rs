//! A start from the work that another run of the same person left on this machine: what there is of it is
//! read from the journal of that run, and from GitHub once its pull request is there, before anything is
//! written down of the new one.

use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_run::{ForgeBranch, HeadRepository, NamedPullRequest, PrState, RunKey};

use super::super::super::journal::Journal;
use super::super::super::journal::record::{Beginning, Record, RunThen};
use super::super::means::Means;
use super::super::open_pull::stands_at;
use super::super::saved;
use super::from_pull;
use crate::failure::Failure;

/// The other run works still, and nobody but its agent has seen the work.
const AT_WORK: &str = "run_from_at_work";
/// Nothing of its work is here.
const GONE: &str = "run_from_gone";
/// Its work goes to another repository.
const ELSEWHERE: &str = "run_from_elsewhere";
/// Its work is on the code of a fork, and only here.
const OF_A_FORK: &str = "run_from_fork";
/// Its pull request takes no more work.
const OVER: &str = "run_from_over";

/// Where the work of another run is.
#[derive(Debug, PartialEq, Eq)]
enum Left<'a> {
    /// In its pull request.
    Shown(&'a PrRef),
    /// On this branch of its checkout, for this base.
    Here {
        branch: &'a BranchName,
        base: &'a str,
    },
}

/// What a run works with that begins from the one in `journal`, by its own `means`: towards the branch of
/// the open pull request of that one, or from its last commit towards its base. That run may be at work in
/// another process, so its journal is only read.
///
/// # Errors
/// The refusal that says why there is nothing to begin from, or why that could not be learned.
pub(super) async fn read(journal: &Journal, means: Means) -> Result<(RunThen, Means), Failure> {
    let run = journal.key();
    let record = saved::read(journal, run)?;
    let (from, means) = match left(&record, &means.destination.repository)? {
        Left::Shown(pull) => {
            let named = from_pull::named(pull.to_string(), &means).await?;
            (None, means.onto_published(&branch_of(run, named)?)?)
        }
        Left::Here { branch, base } => {
            let at = stands_at(&means.checkout, branch).ok_or_else(|| {
                gone(
                    run,
                    &format!("its branch {branch} is not in this checkout any more"),
                )
            })?;
            let base = BranchName::parse(base).map_err(|_| {
                gone(
                    run,
                    "git does not take the name of its base for one of a branch",
                )
            })?;
            (Some(at), means.onto(&base)?)
        }
    };
    let run = run.clone();
    Ok((RunThen { run, from }, means))
}

/// Where the work of the run in `record` is, for a run that works for `repository`.
fn left<'a>(record: &'a Record, repository: &str) -> Result<Left<'a>, Failure> {
    let run = &record.progress.run;
    let key = run.key();
    let to = record.destination.as_ref();
    let to = to
        .filter(|to| to.repository == repository)
        .ok_or_else(|| {
            let why = format!(
                "No run was started from run {key}: by its journal its work does not go to {repository}."
            );
            Failure::refused(ELSEWHERE, why)
        })?;
    if let Some(pull) = run.published() {
        return Ok(Left::Shown(pull));
    }
    if run.state().is_open() {
        let why = format!(
            "No run was started from run {key}: it has not ended and shows nothing yet, so its work can still change. Wait until it has a pull request, or stop it."
        );
        return Err(Failure::refused(AT_WORK, why));
    }
    let begun_from = record.beginning.as_ref().and_then(Beginning::pull);
    if let Some(then) = begun_from.filter(|then| then.from_fork) {
        let pull = &then.asked.pr;
        let why = format!(
            "No run was started from run {key}: it worked with the code of the fork that {pull} is from, which you let run for that run alone. Begin from {pull} again."
        );
        return Err(Failure::refused(OF_A_FORK, why));
    }
    let place = run.workplace();
    let place = place.ok_or_else(|| gone(key, "it ended before it had a branch"))?;
    Ok(Left::Here {
        branch: &place.branch,
        base: &to.base,
    })
}

/// That nothing is left to begin from of the work of `run`.
fn gone(run: &RunKey, why: &str) -> Failure {
    Failure::refused(GONE, format!("No run was started from run {run}: {why}."))
}

/// The branch of the pull request that `run` opened, or went on in, as GitHub `named` it.
fn branch_of(run: &RunKey, named: NamedPullRequest) -> Result<BranchName, Failure> {
    let pull = named.pull_request;
    let refused = |why: &str| {
        let pull = &pull.reference;
        let why = format!("No run was started from run {run}: its pull request {pull} {why}.");
        Failure::refused(OVER, why)
    };
    match named.state {
        PrState::Open => {}
        PrState::Merged => return Err(refused("was merged")),
        PrState::Closed => return Err(refused("was closed")),
    }
    match &pull.head_repository {
        HeadRepository::Own => {}
        HeadRepository::Fork(_) | HeadRepository::Gone => {
            return Err(refused("has a branch that is not in this repository"));
        }
    }
    match &pull.head {
        ForgeBranch::Named(name) => Ok(name.clone()),
        ForgeBranch::Unfit(_) => Err(refused(
            "has a branch whose name git does not take for a branch",
        )),
    }
}

#[cfg(test)]
#[path = "from_run_tests.rs"]
mod tests;
