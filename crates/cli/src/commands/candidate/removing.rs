//! Deleting what is kept of a candidate.

use serde::Serialize;

use yw_candidate::CandidateId;
use yw_run_local::Trees;

use super::checking::{refs_of, tree_of};
use super::composing::{checkout_around, git_failed};
use super::journal::Journals;
use crate::commands::kept::Unread;
use crate::commands::trees_root::runs_root;
use crate::context::Context;
use crate::failure::Failure;

#[derive(Serialize)]
struct Removed<'a> {
    removed: &'a CandidateId,
}

/// Deletes the record of the candidate whose name begins with `start`, what its trials printed, its tree
/// when a check left one, and the refs that hold its commits.
///
/// # Errors
/// A [`Failure`] when there is no such candidate, a newer yw checked it, a check runs, or something cannot
/// be deleted; the record stays then, so the command can be given again.
pub(super) fn remove(start: &str, ctx: &Context) -> Result<(), Failure> {
    let dirs = checkout_around(ctx)?;
    let journals = Journals::of(&dirs, ctx)?;
    let _only = journals.only_check()?;
    let journal = journals.beginning_with(start)?;
    let checkout = dirs.work_tree();
    let tree = match journal.read() {
        Some(Ok(record)) => record.tree,
        Some(Err(unread @ Unread::Newer)) => return Err(journal.unread(&unread)),
        // Where it was is lost with the record. This is where a check from here has it.
        Some(Err(Unread::Broken { .. })) | None => Some(tree_of(journal.id(), checkout)),
    };
    let trees = Trees::new(checkout, &runs_root(checkout));
    if let Some(tree) = tree {
        let cleared = trees.clear_opened(&tree);
        cleared.map_err(|error| git_failed(&error))?;
    }
    let let_go = trees.let_go_under(&refs_of(journal.id()));
    let_go.map_err(|error| git_failed(&error))?;
    journal.remove().map_err(|error| {
        Failure::config(
            "candidate_not_removed",
            format!("{} cannot be deleted: {error}.", journal.dir().display()),
        )
    })?;
    let removed = Removed {
        removed: journal.id(),
    };
    ctx.printer.show(&removed, || {
        format!(
            "Nothing is kept of candidate {} any more. The branches of its changes are as they were.",
            journal.id().short()
        )
    });
    Ok(())
}
