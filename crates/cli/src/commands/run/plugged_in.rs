//! The extensions that judge the work of the runs of a checkout.

use std::ffi::OsString;
use std::path::Path;

use yw_run_local::{ExtensionPin, ExtensionRefused, Extensions, RunSettings, Trees};

use super::work::runs_root;
use crate::built_in::finder;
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
    plugged_in_again(settings, checkout, &[], lookup).map_err(|refused| unusable(&refused))
}

/// The same for a run that began with those of these `pins`. One that is another one now is told
/// before anything else that is in the way.
///
/// # Errors
/// [`ExtensionRefused`] with the first thing that is.
pub(super) fn plugged_in_again(
    settings: &RunSettings,
    checkout: &Path,
    pins: &[ExtensionPin],
    lookup: &dyn Fn(&str) -> Option<String>,
) -> Result<Extensions, ExtensionRefused> {
    let trees = Trees::new(checkout, &runs_root(checkout));
    let terminal = |name: &str| lookup(name).map(OsString::from);
    Extensions::find(settings, &trees, &finder(), pins, &terminal)
}

/// What keeps a program from judging work, as the failure of a command.
pub(super) fn unusable(refused: &ExtensionRefused) -> Failure {
    Failure::config("extension_unusable", sentence(&refused.to_string()))
        .telling(sentence(&refused.diagnostic()))
}
