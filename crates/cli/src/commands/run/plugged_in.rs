//! The extensions that judge the work of the runs of a checkout.

use std::ffi::OsString;
use std::path::Path;

use yw_domain::run::story::plain_line;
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
    lookup: &(dyn Fn(&str) -> Option<String> + Sync),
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
    lookup: &(dyn Fn(&str) -> Option<String> + Sync),
) -> Result<Extensions, ExtensionRefused> {
    let trees = Trees::new(checkout, &runs_root(checkout));
    let terminal = |name: &str| lookup(name).map(OsString::from);
    Extensions::find(settings, &trees, &finder(), pins, &terminal)
}

/// Those that lend places for the commands of `settings`, for work in `trees`, whichever versions are there
/// now. One that judges work and cannot be used is not in their way.
///
/// # Errors
/// [`ExtensionRefused`] with the first thing that keeps one from lending.
pub(super) fn lenders(
    settings: &RunSettings,
    trees: &Trees,
    lookup: &(dyn Fn(&str) -> Option<String> + Sync),
) -> Result<Extensions, ExtensionRefused> {
    if settings.executors.is_empty() {
        return Ok(Extensions::default());
    }
    let lending = RunSettings {
        checks: Vec::new(),
        ..settings.clone()
    };
    let terminal = |name: &str| lookup(name).map(OsString::from);
    Extensions::find(&lending, trees, &finder(), &[], &terminal)
}

/// What keeps a program from judging work, as the failure of a command.
pub(super) fn unusable(refused: &ExtensionRefused) -> Failure {
    Failure::config("extension_unusable", sentence(&in_words(refused)))
        .telling(sentence(&refused.diagnostic()))
}

/// The same in words for a terminal. They repeat what a stranger wrote into a manifest.
pub(super) fn in_words(refused: &ExtensionRefused) -> String {
    plain_line(&refused.to_string())
}

#[cfg(test)]
mod tests {
    use yw_extension::ManifestError;
    use yw_extension_host::NotInstalled;

    use super::*;

    #[test]
    fn what_a_manifest_holds_does_nothing_to_the_terminal_that_it_is_told_on() {
        let form = ManifestError::Form("line 2: unknown field `\u{1b}[2J\n`".to_owned());
        let refused = ExtensionRefused::Unfit {
            manifest: "/opt/licences/extension.toml".into(),
            why: NotInstalled::Said(form),
        };
        let told = unusable(&refused).message;
        assert!(
            told.contains("unknown field") && told.contains("[2J"),
            "{told:?}"
        );
        assert!(!told.contains(char::is_control), "{told:?}");
    }
}
