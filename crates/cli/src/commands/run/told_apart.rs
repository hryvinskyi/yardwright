//! What the person of a run is told once its open pull request and the run went apart: what is the matter,
//! and the command by which they agree to it.

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::run::drift::ToldDrift;
use yw_run::RunKey;

use super::super::journal::record::Record;
use super::open_pull::OpenPull;
use crate::failure::Failure;

/// The command that has run `key` keep its pull request on `base`, or gives it that one.
pub(super) fn to_retarget(key: &RunKey, base: &BranchName) -> String {
    let base = base.as_str().replace('\'', "'\\''");
    format!("yw run retarget {key} --base '{base}'")
}

/// The command that has run `key` go on from `commit`.
pub(super) fn to_go_on_from(key: &RunKey, commit: &CommitSha) -> String {
    format!("yw run go-on-from {key} {commit}")
}

/// What there is to do about each way in which the run and its pull request went apart.
pub(super) fn advice(record: &Record) -> Option<String> {
    let key = record.progress.run.key();
    let ToldDrift {
        target,
        head,
        unpublished,
    } = record.told_drift();
    let target = target.map(|base| {
        let keep = to_retarget(key, &base);
        format!("; its pull request goes into {base} now, keep to that by {keep}")
    });
    let head = head.map(|head| {
        let agree = to_go_on_from(key, &head);
        format!("; others put commits on it, go on from them by {agree}")
    });
    let left = unpublished.then(|| {
        format!("; it left work that is not in there, publish it by yw run publish {key}")
    });
    let all: String = [target, head, left].into_iter().flatten().collect();
    (!all.is_empty()).then_some(all)
}

/// Refuses work on a run whose `pull` request goes into another branch than the one it works against.
pub(super) fn goes_elsewhere(key: &RunKey, pull: &OpenPull) -> Failure {
    let (before, now) = (&pull.target.base, &pull.base);
    let keep = to_retarget(key, now);
    Failure::refused(
        "run_pull_retargeted",
        format!(
            "The pull request of run {key} goes into {now} now, and the run works against {before}. Have the run keep to {now}: {keep}. Or give the pull request its old base on the forge."
        ),
    )
}

/// Refuses work on a run at whose `pull` request others are, `so` that it does not do what was asked.
pub(super) fn others_pushed(key: &RunKey, pull: &OpenPull, so: &str) -> Failure {
    let head = &pull.head;
    let agree = to_go_on_from(key, head);
    Failure::refused(
        "run_branch_moved",
        format!(
            "Somebody else pushed to the branch of run {key}, {so} Look at commit {head}; to have the run go on from there, use {agree}."
        ),
    )
}

/// Refuses the word for one commit where the `pull` request shows another.
pub(super) fn another_commit(key: &RunKey, pull: &OpenPull) -> Failure {
    let head = &pull.head;
    let agree = to_go_on_from(key, head);
    Failure::refused(
        "run_commit_changed",
        format!(
            "The branch of run {key} is at commit {head}, which is not the one you agreed to. Look at it again, then use {agree}."
        ),
    )
}
