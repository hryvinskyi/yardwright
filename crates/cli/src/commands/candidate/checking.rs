//! Joining the changes of a candidate and checking what they make together.

use std::env::consts::{ARCH, OS};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use time::OffsetDateTime;

use yw_candidate::{CandidateId, Examined, Revision, Trial, Verdict, examine, still_telling};
use yw_client::git_dirs::GitDirs;
use yw_domain::commit::CommitSha;
use yw_run_local::{
    Bounds, Environment, GaveUp, TreeError, TreeTrials, Trees, git_version, remakes_merges,
};

use super::asked::carried::carry_out;
use super::checkout::{checkout_around, git_failed};
use super::composing::{Composed, compose_until};
use super::following::Keeping;
use super::journal::{Journals, not_kept};
use super::record::{Machine, Record, VERSION};
use super::report::Report;
use super::shown::ShownCandidate;
use crate::cli::CheckCandidateArgs;
use crate::commands::kept::clear;
use crate::commands::stop_signals::{signals, stopped};
use crate::commands::trees_root::runs_root;
use crate::context::{Context, host_name};
use crate::failure::Failure;

/// The two directories that the outputs of a candidate are in by turns, so that those of a check stay until
/// the next one has a result.
const OUTPUTS: [&str; 2] = ["trials-1", "trials-2"];

/// Checks the candidate that `args` ask for, and looks for what breaks it.
///
/// # Errors
/// A [`Failure`] when it does not pass, or could not be checked.
pub(super) async fn check(args: CheckCandidateArgs, ctx: &Context) -> Result<(), Failure> {
    if let Some(asked) = args.from.asked.clone() {
        return carry_out(&asked, ctx, async |stop, carrying| {
            check_until(stop, args, |id| carrying.is_about(id), ctx).await
        })
        .await;
    }
    let (stop, _heard) = signals();
    check_until(&stop, args, |_| {}, ctx).await
}

/// As [`check`], until it is told to `stop`. `is_known` gets the id of the candidate once its changes are put
/// together.
async fn check_until(
    stop: &Arc<AtomicBool>,
    args: CheckCandidateArgs,
    is_known: impl FnOnce(&CandidateId),
    ctx: &Context,
) -> Result<(), Failure> {
    let machine = this_machine()?;
    let dirs = checkout_around(ctx)?;
    let journals = Journals::of(&dirs, ctx)?;
    let _only = journals.only_check()?;
    clear_broken_off(&journals, &dirs, ctx);
    let named = args.compose.changes.clone();
    let composed = compose_until(stop, args.compose, &dirs, ctx).await;
    if stop.load(Ordering::SeqCst) {
        return Err(stopped());
    }
    let composed = composed?;
    is_known(&composed.id);
    let journal = journals.journal(&composed.id);
    let kept = journal.read().transpose();
    let kept = kept.map_err(|unread| journal.unread(&unread))?;

    let tree = tree_of(&composed.id, dirs.work_tree());
    let steps = composed.candidate.scenario();
    let is_first = |record: &Record| record.outputs == OUTPUTS[0];
    let outputs = OUTPUTS[usize::from(kept.as_ref().is_some_and(is_first))];
    let (checked_by, began_at) = (journals.holder(), OffsetDateTime::now_utc());
    let new = Record {
        version: VERSION,
        candidate: ShownCandidate::of(&composed),
        named,
        prepare: steps.prepare().to_vec(),
        checks: steps.checks().to_vec(),
        machine,
        outputs: outputs.to_owned(),
        tree: Some(tree.clone()),
        checked_by,
        anew_since: None,
        began_at,
        tried_at: None,
        trials: Vec::new(),
        verdict: None,
    };
    let (record, fresh) = match kept {
        Some(kept) if args.go_on => (going_on(new, kept), None),
        Some(kept) => (
            Record {
                tree: Some(tree.clone()),
                checked_by,
                anew_since: Some(began_at),
                ..kept
            },
            Some(new),
        ),
        None => {
            if args.go_on {
                ctx.printer
                    .note("nothing is kept of this candidate, so it is checked from the start");
            }
            (new, None)
        }
    };
    let mut keeping = Keeping {
        journal: &journal,
        record,
        fresh,
        deadline: Instant::now() + composed.scenario.time,
        printer: ctx.printer,
    };
    try_all(
        &composed,
        &mut keeping,
        (&dirs, tree, Arc::clone(stop)),
        ctx,
    )?;
    let report = Report::of(&keeping.record, &journal);
    ctx.printer.show(&report, || report.text());
    keeping.record.verdict.as_ref().map_or(Ok(()), ended)
}

/// The check `new`, with those trials of an earlier one of the same candidate, `kept`, that still tell
/// something.
fn going_on(new: Record, kept: Record) -> Record {
    Record {
        outputs: kept.outputs,
        began_at: kept.began_at,
        tried_at: kept.tried_at,
        trials: still_telling(kept.trials),
        ..new
    }
}

/// Makes the trials that `composed` takes, in the tree given with the checkout and what stops them, and
/// writes down what came of them. The tree is gone then.
fn try_all(
    composed: &Composed,
    keeping: &mut Keeping<'_>,
    (dirs, tree, stop): (&GitDirs, PathBuf, Arc<AtomicBool>),
    ctx: &Context,
) -> Result<(), Failure> {
    let checkout = dirs.work_tree();
    let trees =
        Trees::new(checkout, &runs_root(checkout)).with_budget(keeping.deadline, Arc::clone(&stop));
    let records = keeping.outputs();
    let known = match &keeping.fresh {
        Some(_) => Vec::new(),
        None => keeping.record.trials.clone(),
    };
    if known.is_empty() {
        clear(&records).map_err(|error| not_kept(&error))?;
    }
    keeping.write().map_err(|error| not_kept(&error))?;
    ctx.printer.note(&format!(
        "what the commands print goes to {}",
        records.display()
    ));
    let bounds = Bounds {
        tree: tree.clone(),
        records,
        deadline: keeping.deadline,
        stop,
    };
    let examined = examined(composed, known, &trees, bounds, keeping, ctx);
    if examined.is_ok()
        && let Some(fresh) = keeping.fresh.take()
    {
        keeping.record = fresh;
    }
    keeping.record.tree = is_left(&trees, &tree, ctx).then_some(tree);
    keeping.record.is_let_go();
    let is_known = examined.map(|examined| {
        keeping.record.trials = examined.trials;
        keeping.record.verdict = Some(examined.verdict);
    });
    keeping.write().map_err(|error| not_kept(&error))?;
    // After a stop too: the check that goes on from there joins none of them again.
    if let Err(error) = hold(&trees, &keeping.record) {
        ctx.printer.warn(&format!(
            "the commits that the changes make together could not be kept: {error}. Git deletes them after \
             some time."
        ));
    }
    is_known
}

/// What the trials of `composed` show, of which `known` were made before.
fn examined(
    composed: &Composed,
    known: Vec<Trial>,
    trees: &Trees,
    bounds: Bounds,
    keeping: &mut Keeping<'_>,
    ctx: &Context,
) -> Result<Examined, Failure> {
    let own = |name: &str| ctx.var(name).map(OsString::from);
    let variables = composed.candidate.scenario().variables();
    let variables: Vec<String> = variables.iter().cloned().collect();
    let environment = Environment::new(&own, &variables);
    let id = keeping.journal.id();
    let mut trials = TreeTrials::new(
        trees,
        environment,
        (&composed.candidate, id),
        bounds,
        keeping,
    )
    .map_err(|error| git_failed(&error))?;
    let examined = examine(
        &composed.candidate,
        &mut trials,
        known,
        composed.scenario.trials,
    );
    examined.map_err(|gave_up| match gave_up {
        GaveUp::Stopped => Failure::unreachable(
            "stopped",
            "Stopped. What was tried is kept: the same command with --continue goes on from there.",
        ),
        GaveUp::NotKept(error) => not_kept(&error),
    })
}

/// Removes `tree`, if it is there. Whether it still is.
fn is_left(trees: &Trees, tree: &Path, ctx: &Context) -> bool {
    let cleared = trees.clear_opened(tree);
    if let Err(error) = &cleared {
        ctx.printer.warn(&format!(
            "the tree of the trials is still there: {error}. The next check tries again to remove it."
        ));
    }
    cleared.is_err()
}

/// Removes the trees of checks that were broken off.
fn clear_broken_off(journals: &Journals, dirs: &GitDirs, ctx: &Context) {
    let checkout = dirs.work_tree();
    let trees = Trees::new(checkout, &runs_root(checkout));
    for journal in journals.all() {
        // Another version of yw, or nobody, knows what to do about the ones that cannot be read.
        let Some(Ok(mut record)) = journal.read() else {
            continue;
        };
        let Some(tree) = record.tree.take() else {
            continue;
        };
        if is_left(&trees, &tree, ctx) {
            continue;
        }
        record.is_let_go();
        if let Err(error) = journal.write(&record) {
            tracing::debug!(%error, "that a tree is gone could not be written down");
        }
    }
}

/// Where a check that is made from `checkout` has the tree of the candidate called `id`.
pub(super) fn tree_of(id: &CandidateId, checkout: &Path) -> PathBuf {
    runs_root(checkout).join(format!("candidate-{}", id.short()))
}

/// What the refs that hold the commits of the candidate called `id` are under.
pub(super) fn refs_of(id: &CandidateId) -> String {
    format!("refs/yw/candidates/{id}/")
}

/// Keeps the commits that `record` tells of, so that git does not clear them away.
fn hold(trees: &Trees, record: &Record) -> Result<(), TreeError> {
    let folder = refs_of(&record.candidate.id);
    trees.let_go_under(&folder)?;
    let keep = |name: &str, commit: Option<&Revision>| match commit {
        Some(commit) => trees.hold(
            &format!("{folder}{name}"),
            &CommitSha::parse_full(commit.as_str())?,
        ),
        None => Ok(()),
    };
    keep("whole", record.whole())?;
    keep("minimal", record.minimal())
}

/// This machine, if its Git can join commits the same way everywhere.
fn this_machine() -> Result<Machine, Failure> {
    let git = remakes_merges().and_then(|is_able| Ok((is_able, git_version()?)));
    let (is_able, version) = git.map_err(|error| {
        Failure::config("git_failed", format!("Git could not be started: {error}."))
    })?;
    if !is_able {
        return Err(Failure::config(
            "git_too_old",
            format!(
                "Joining changes without the settings of this machine takes Git 2.41 or newer, and this is {version}."
            ),
        ));
    }
    Ok(Machine {
        name: host_name()?.to_string(),
        system: format!("{OS} {ARCH}"),
        git: version,
    })
}

/// How the command ends that found this.
fn ended(verdict: &Verdict) -> Result<(), Failure> {
    let failure = match verdict {
        Verdict::Passed => return Ok(()),
        Verdict::NoAnswer { .. } => Failure::unreachable(
            "no_answer",
            "Whether the candidate passes is not known: its trials gave no answer.",
        ),
        Verdict::Unsteady { .. } => Failure::refused(
            "candidate_unsteady",
            "The candidate did not pass: a check of it is not steady.",
        ),
        Verdict::BaseFails { .. } => Failure::refused(
            "base_fails",
            "The candidate did not pass: its base fails by itself.",
        ),
        Verdict::Broken { .. } => {
            Failure::refused("candidate_broken", "The candidate did not pass.")
        }
    };
    Err(failure.after_answer())
}
