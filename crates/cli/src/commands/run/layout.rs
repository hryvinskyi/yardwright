//! Where the checkout of a run lies on this machine, and where the trees of its runs do.

use std::path::{Path, PathBuf};

use yw_client::git_dirs::GitDirs;

use super::super::journal::record::Record;
use crate::failure::Failure;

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

/// Where the trees of a checkout's runs lie: beside it, as `<checkout>-runs`.
pub(in crate::commands::run) fn runs_root(checkout: &Path) -> PathBuf {
    let mut name = checkout
        .file_name()
        .map(std::ffi::OsStr::to_os_string)
        .unwrap_or_default();
    name.push("-runs");
    checkout.with_file_name(name)
}
