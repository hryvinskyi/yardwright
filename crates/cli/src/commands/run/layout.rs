//! Where the checkout of a run lies on this machine, and where the trees of its runs do.

use yw_client::git_dirs::GitDirs;
use yw_run_local::Trees;

use super::super::journal::record::Record;
use crate::failure::Failure;

pub(in crate::commands::run) use crate::commands::trees_root::runs_root;

pub(super) fn checkout_of(record: &Record) -> Result<GitDirs, Failure> {
    GitDirs::at(&record.checkout).ok_or_else(|| {
        Failure::config(
            "no_checkout",
            format!(
                "The checkout of run {}, {}, is gone.",
                record.progress.run.key(),
                record.checkout.display()
            ),
        )
    })
}

/// The trees of the runs of the record's checkout, which keep out of every commit what the run began
/// with copying into its own.
pub(super) fn run_trees(record: &Record) -> Trees {
    let trees = Trees::new(&record.checkout, &runs_root(&record.checkout));
    match &record.policy {
        Some(policy) => trees.with_copied(policy.settings.copy.clone()),
        None => trees,
    }
}
