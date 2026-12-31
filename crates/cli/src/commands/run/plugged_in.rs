//! The programs that are plugged in to judge the work of the runs of a checkout.

use std::ffi::OsString;
use std::path::Path;

use yw_run_local::{Extensions, RunSettings, Trees};

use super::work::runs_root;
use crate::failure::{Failure, sentence};

/// Those that the checks of `settings` name, for the work of this `checkout`, with the variables that `lookup`
/// has for them. None of them is started.
///
/// # Errors
/// A [`Failure`] with the first thing that keeps one from judging that work.
pub(super) fn plugged_in(
    settings: &RunSettings,
    checkout: &Path,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> Result<Extensions, Failure> {
    let trees = Trees::new(checkout, &runs_root(checkout));
    let terminal = |name: &str| lookup(name).map(OsString::from);
    Extensions::find(settings, &trees, &terminal).map_err(|refused| {
        Failure::config("extension_unusable", sentence(&refused.to_string()))
            .telling(sentence(&refused.diagnostic()))
    })
}
