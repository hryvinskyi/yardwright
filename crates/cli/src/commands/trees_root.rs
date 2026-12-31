//! Where the trees lie that yw makes for its own work.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The directory of the trees made for work in `checkout`: beside it, as `<checkout>-runs`.
pub(super) fn runs_root(checkout: &Path) -> PathBuf {
    let mut name = checkout
        .file_name()
        .map(OsStr::to_os_string)
        .unwrap_or_default();
    name.push("-runs");
    checkout.with_file_name(name)
}
