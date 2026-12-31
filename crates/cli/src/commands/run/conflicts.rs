//! `yw run conflicts`: whether the work of a run conflicts with the branch its pull request goes into, and
//! in which files. It is reckoned without a tree, and changes no branch and no tree.

use std::sync::Arc;
use std::time::{Duration, Instant};

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::conflicts::BaseConflicts;
use yw_run::RunKey;
use yw_run_local::{Conflicts, TreeError, Trees};

use super::super::journal::record::Record;
use super::found::Found;
use super::layout::run_trees;
use crate::context::Context;
use crate::failure::Failure;

/// How long it may take to reckon them. Most of it is for a base that has to be fetched.
const TIME: Duration = Duration::from_secs(10 * 60);

/// What is merged to see whether it conflicts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::commands::run) struct ToMerge {
    /// The commit that the pull request shows.
    pub own: CommitSha,
    /// The pull request.
    pub pull: PrRef,
    /// The base of the run's work, in the form of the settings.
    pub base: String,
    /// The branch that others had the pull request go into since, beside that base.
    pub moved_to: Option<BranchName>,
}

/// What the run in `record` merges, as its pull request was last seen.
///
/// # Errors
/// The refusal that says why there is nothing to merge.
pub(in crate::commands::run) fn to_merge(record: &Record) -> Result<ToMerge, Failure> {
    let run = &record.progress.run;
    let key = run.key();
    if run.state().plain().is_over() {
        return Err(Failure::refused(
            "run_over",
            format!("Run {key} is over, so its work goes into no base any more."),
        ));
    }
    let mut attempts = [&record.publication, &record.standing]
        .into_iter()
        .flatten();
    let shown = attempts.find_map(|attempt| Some((&attempt.target, attempt.shown_in()?)));
    let (target, pull) = shown.ok_or_else(|| {
        Failure::refused(
            "run_without_pull",
            format!("Run {key} has no pull request yet that could conflict."),
        )
    })?;
    let policy = record.policy.as_ref().ok_or_else(|| {
        Failure::refused(
            "run_without_base",
            format!("Run {key} was begun by an older yw, which did not write down its base."),
        )
    })?;
    let drift = record.told_drift();
    let ci = record.ci.as_ref().filter(|ci| ci.head == target.head);
    let with_base = ci.and_then(|ci| ci.with_base.clone());
    Ok(ToMerge {
        own: drift
            .head
            .or(with_base)
            .unwrap_or_else(|| target.head.clone()),
        pull: pull.clone(),
        base: record.at_work_by(&policy.settings).base,
        moved_to: drift.target,
    })
}

/// The trees of the run in `record`, which give up on its remote after a while.
pub(in crate::commands::run) fn trees_to_reckon(record: &Record) -> Trees {
    run_trees(record).with_budget(Instant::now() + TIME, Arc::default())
}

/// Whether what is `to_merge` conflicts, and in which files. A commit of others is brought here first.
///
/// # Errors
/// Why that cannot be reckoned here.
pub(in crate::commands::run) fn reckoned(
    trees: &Trees,
    to_merge: &ToMerge,
) -> Result<BaseConflicts, Failure> {
    let conflicts = merged(trees, to_merge).map_err(|error| {
        tracing::debug!(%error, "the conflicts of a run could not be reckoned");
        let why = error.diagnostic();
        Failure::refused(
            "run_conflicts_unknown",
            format!("Whether the work conflicts with its base could not be reckoned: {why}."),
        )
    })?;
    match conflicts {
        Conflicts::None => Ok(BaseConflicts::None),
        Conflicts::In(files) => Ok(BaseConflicts::InFiles { files }),
        Conflicts::Unnamed => Ok(BaseConflicts::Unnamed),
        Conflicts::CannotSay => Err(Failure::refused(
            "git_too_old",
            "The machine of the run needs Git 2.41 or newer to tell the files that conflict.",
        )),
    }
}

fn merged(trees: &Trees, to_merge: &ToMerge) -> Result<Conflicts, TreeError> {
    let ToMerge {
        own,
        pull,
        base,
        moved_to,
    } = to_merge;
    if !trees.knows(own)? {
        let shown = format!("refs/pull/{}/head", pull.number());
        trees.bring_commit(base, &shown, own)?;
    }
    match moved_to {
        Some(branch) => trees.conflicts(own, &trees.beside(base, branch)?),
        None => trees.conflicts(own, base),
    }
}

/// Prints whether the work of the run `key` conflicts with its base, and in which files.
///
/// # Errors
/// A [`Failure`] when there is no such run, it has no pull request, or that cannot be reckoned here.
pub fn conflicts(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let record = Found::of(key, ctx)?.record;
    let to_merge = to_merge(&record)?;
    let conflicts = reckoned(&trees_to_reckon(&record), &to_merge)?;
    let base = match &to_merge.moved_to {
        Some(branch) => branch.as_str(),
        None => &to_merge.base,
    };
    ctx.printer
        .show(&conflicts, || in_words(key, base, &conflicts));
    Ok(())
}

fn in_words(key: &RunKey, base: &str, conflicts: &BaseConflicts) -> String {
    let said = match conflicts {
        BaseConflicts::Reckoning => {
            return format!("Whether run {key} conflicts is being reckoned.");
        }
        BaseConflicts::None => format!("Run {key} does not conflict with {base}."),
        BaseConflicts::InFiles { files } => {
            let mut said = format!("Run {key} conflicts with {base} in");
            let names = files.names();
            for name in names {
                said.push_str(&format!("\n  {name}"));
            }
            if !files.is_whole() {
                let others = if names.is_empty() { "" } else { "other " };
                said.push_str(&format!("\n  {others}files whose names cannot be shown"));
            }
            said
        }
        BaseConflicts::Unnamed => format!(
            "Run {key} conflicts with {base}, and Git names no file: a folder went to two places."
        ),
        BaseConflicts::Unknown { why } => return why.to_string(),
    };
    format!(
        "{said}\nThis goes by what yw last saw in the pull request. yw run status looks there again."
    )
}

#[cfg(test)]
#[path = "conflicts_tests.rs"]
mod tests;
