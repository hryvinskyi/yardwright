//! A start from the work that another run of the same person left on this machine: what there is of it is
//! read from the journal of that run, and from GitHub once its pull request is there, before anything is
//! written down of the new one.

use std::path::Path;

use yw_client::git_dirs::GitDirs;
use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_run::{ForgeBranch, HeadRepository, PrState, PullRequest, RunKey, StartCommit};
use yw_run_local::{RunSettings, Trees};

use super::super::super::journal::Journal;
use super::super::super::journal::record::{BranchDeletion, Record, RunThen};
use super::super::branch_names::BranchNames;
use super::super::layout::runs_root;
use super::super::means::{Means, beside, beside_as_published};
use super::super::open_pull::stands_at;
use super::super::saved;
use super::from_pull;
use crate::failure::Failure;

/// The other run works still, and nobody but its agent has seen the work.
const AT_WORK: &str = "run_from_at_work";
/// Nothing of its work is here.
const GONE: &str = "run_from_gone";
/// Its work goes to another repository, or is in another clone of this one.
const ELSEWHERE: &str = "run_from_elsewhere";
/// Its pull request takes no more work.
const OVER: &str = "run_from_over";

/// Where the work of another run is.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Left<'a> {
    /// In its pull request.
    Shown(&'a PrRef),
    /// On a branch of its checkout alone.
    Here(Kept<'a>),
}

/// The work of a run that is on a branch of its checkout and nowhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Kept<'a> {
    /// The checkout.
    pub(super) checkout: &'a Path,
    /// The branch.
    pub(super) branch: &'a BranchName,
    /// The base it is for.
    pub(super) base: &'a str,
}

/// Where a run is to begin.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    /// The checkout.
    pub(super) checkout: &'a Path,
    /// Its run settings.
    pub(super) settings: &'a RunSettings,
    /// The repository that work by those goes to; none where it goes nowhere from there.
    pub(super) repository: Option<&'a str>,
    /// The names that the branches of this machine's runs have.
    pub(super) names: &'a BranchNames,
}

impl Place<'_> {
    pub(super) fn trees(&self) -> Trees {
        Trees::new(self.checkout, &runs_root(self.checkout))
    }

    /// The branch that a run is based on which begins from the pull request of `run`, as that stands on
    /// GitHub, and how the settings would name it.
    ///
    /// # Errors
    /// The refusal that says why nothing goes into that branch.
    pub(super) fn shown(
        &self,
        run: &RunKey,
        pull: &PullRequest,
        state: PrState,
    ) -> Result<(BranchName, String), Failure> {
        let branch = branch_of(run, pull, state)?;
        let base = beside_as_published(&self.trees(), self.settings, &branch)?;
        Ok((branch, base))
    }

    /// The last commit on the branch where `run` left the work that is `kept`, and how the settings would
    /// name its base.
    ///
    /// # Errors
    /// The refusal that says what of it is not there any more, or in which other clone it is.
    pub(super) fn here(
        &self,
        run: &RunKey,
        kept: Kept<'_>,
    ) -> Result<(CommitSha, String), Failure> {
        let Kept {
            checkout,
            branch,
            base,
        } = kept;
        let there = GitDirs::at(checkout)
            .ok_or_else(|| gone(run, "the checkout that it worked in is not there any more"))?;
        let here = GitDirs::at(self.checkout);
        if !here.is_some_and(|here| here.same_repository(&there)) {
            return Err(in_another_clone(run, checkout));
        }
        let at = stands_at(self.checkout, branch).ok_or_else(|| {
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
        let trees = self.trees();
        let base = beside(&trees, self.settings, &base)?;
        let shared = trees.base_in(&at, &base).map_err(|error| {
            tracing::debug!(%error, %run, "the branch of a run could not be compared with its base");
            gone(run, "git finds nothing that its branch shares with its base")
        })?;
        if shared == at {
            return Err(gone(
                run,
                "its branch holds no commit that its base does not have",
            ));
        }
        Ok((at, base))
    }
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
    let names = BranchNames::of(&journal.beside());
    let goes_to = means.goes.base_branch();
    let place = Place {
        checkout: &means.checkout,
        settings: &means.settings,
        repository: goes_to.repository.as_deref(),
        names: &names,
    };
    let (from, base) = match left(&record, place.repository, place.names)? {
        Left::Shown(pull) => {
            let named = from_pull::named(pull.to_string(), &means).await?;
            let (_, base) = place.shown(run, &named.pull_request, named.state)?;
            (None, base)
        }
        Left::Here(kept) => {
            let (commit, base) = place.here(run, kept)?;
            let began = record.progress.run.workplace();
            let began = began.and_then(|place| place.from.as_ref());
            let shown = began.and_then(StartCommit::shown);
            let shown = shown.cloned().map(Box::new);
            (Some(StartCommit::OnlyHere { commit, shown }), base)
        }
    };
    let then = RunThen {
        run: run.clone(),
        from,
        fork_code: record.works_with_fork_code(),
    };
    Ok((then, means.towards(base)?))
}

/// Where the work of the run in `record` is, for a run that works for `repository`, where the work of either goes
/// to one. The `names` are those that the branches of this machine's runs have.
///
/// # Errors
/// The refusal that says why no other run begins from it.
pub(super) fn left<'a>(
    record: &'a Record,
    repository: Option<&str>,
    names: &BranchNames,
) -> Result<Left<'a>, Failure> {
    let run = &record.progress.run;
    let key = run.key();
    let to = record.destination.as_ref();
    let to = to.filter(|to| repository.is_none_or(|here| to.repository == here));
    let to = to.ok_or_else(|| {
        let here = repository.unwrap_or("the repository of this checkout");
        let why = format!(
            "No run was started from run {key}: by its journal its work does not go to {here}."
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
    // A later run can have the name of its branch by now.
    if let Some(deletion) = &record.branch_deletion {
        let why = match deletion {
            BranchDeletion::Begun { .. } => "the deletion of its work was begun",
            BranchDeletion::Done => "its work was deleted",
        };
        return Err(gone(key, why));
    }
    if names.went_on_from(record) {
        let why = "its branch was deleted, and a later run has the name of that";
        return Err(gone(key, why));
    }
    let place = run.workplace();
    let place = place.ok_or_else(|| gone(key, "it ended before it had a branch"))?;
    Ok(Left::Here(Kept {
        checkout: &record.checkout,
        branch: &place.branch,
        base: &to.base,
    }))
}

/// That the work of `run` is only in the clone whose `checkout` it worked in. Which directory that is stays on
/// this machine.
fn in_another_clone(run: &RunKey, checkout: &Path) -> Failure {
    let why = |clone: &str| {
        format!(
            "No run was started from run {run}: its work is only in {clone}. Start the new run there."
        )
    };
    let named = format!("another clone of the repository, {}", checkout.display());
    let told = "another clone of the repository on that machine";
    Failure::refused(ELSEWHERE, why(&named)).telling(why(told))
}

/// That nothing is left to begin from of the work of `run`.
fn gone(run: &RunKey, why: &str) -> Failure {
    Failure::refused(GONE, format!("No run was started from run {run}: {why}."))
}

/// The branch of the pull request that `run` opened, or went on in, as that stands on GitHub.
fn branch_of(run: &RunKey, pull: &PullRequest, state: PrState) -> Result<BranchName, Failure> {
    let refused = |why: &str| {
        let pull = &pull.reference;
        let why = format!("No run was started from run {run}: its pull request {pull} {why}.");
        Failure::refused(OVER, why)
    };
    match state {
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
