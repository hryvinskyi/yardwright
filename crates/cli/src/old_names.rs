//! The names of before that still work: the program's own, `dibs`, and those of the variables and files it
//! reads. What a run says of them is said here, once.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use yw_client::checkout::Checkout;
use yw_client::update::{UpdateError, install};
use yw_domain::config_names::ConfigNames;
use yw_domain::program;

use crate::failure;
use crate::output::Printer;

/// The name the program was started by: the file name of its first argument, without its
/// extension, when that is one of the program's names, and its own name otherwise.
pub fn started_as(args: &[OsString]) -> &'static str {
    args.first()
        .and_then(|first| Path::new(first).file_stem())
        .and_then(|stem| stem.to_str())
        .map_or(program::NAME, program::started_as)
}

/// Adds the program under its own name beside the `dibs` the person started, found from `first`,
/// the program's first argument, and the search path in `env`, when that carries the older name
/// alone. Answers the file the program runs from afterwards, `running` unless the own name was
/// added, and the sentence saying what the person should know: why the own name could not be
/// added, or that the older name stays a separate copy beside it.
pub fn add_own_name(
    first: Option<&OsString>,
    env: &HashMap<String, String>,
    running: PathBuf,
) -> (PathBuf, Option<String>) {
    let search_path = env
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("PATH"))
        .map(|(_, value)| value.as_str());
    let started = install::started_file(first.map(OsString::as_os_str), search_path, &running);
    let said = |error: &UpdateError| failure::sentence(&error.to_string());
    match install::add_own_name(&started, &running) {
        Ok(Some(added)) => (added.path, added.older_kept.as_ref().map(said)),
        Ok(None) => (running, None),
        Err(error) => (running, Some(said(&error))),
    }
}

/// What the older names came to, and which files are ignored: each variable read in place of an
/// unset new one, each ignored because its new one is set to another value, a checkout's
/// configuration files that another governs in place of, the program's own name that could not be
/// added beside its older one (or was, beside an older name that stays a copy), and, for a person,
/// that the program was started by its older name. It is said once per run.
pub struct OldNames {
    notices: Vec<String>,
}

impl OldNames {
    /// What `names` came to.
    pub fn of(names: &ConfigNames) -> Self {
        let notices = names
            .read_in_place
            .iter()
            .map(ToString::to_string)
            .chain(names.ignored.iter().map(ToString::to_string))
            .collect();
        Self { notices }
    }

    /// Adds what there is to say of the program's own name.
    pub fn add_own_name(&mut self, said: Option<String>) {
        self.notices.extend(said);
    }

    /// Adds the sentences saying which configuration files the checkout of the current directory
    /// ignores, when it ignores one. A hook never adds them: there the session's brief says it.
    pub fn add_ignored_files(&mut self) {
        let ignored = std::env::current_dir()
            .ok()
            .and_then(|cwd| Checkout::discover(&cwd).ok().flatten())
            .and_then(|checkout| checkout.ignored_files());
        self.notices.extend(ignored);
    }

    /// Adds the sentence saying that `dibs` is now called `yw`, when the program was started by
    /// its older name and a person reads standard error (`terminal`).
    pub fn add_renamed(&mut self, started_as: &str, terminal: bool) {
        if terminal && started_as == program::OLDER_NAME {
            self.notices.push(
                "dibs is now called yw: run yw in its place; dibs still runs it for now."
                    .to_owned(),
            );
        }
    }

    /// Says it on standard error, to the person who runs the command.
    pub fn to_person(&self, printer: Printer) {
        for notice in &self.notices {
            printer.warn(notice);
        }
    }

    /// Says it in the log, where an agent host reads the command's standard streams.
    pub fn to_log(&self) {
        for notice in &self.notices {
            tracing::warn!("{notice}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn started_by_the_older_name_where_a_person_reads_standard_error_it_says_the_program_is_now_yw()
    {
        for (started_as, terminal, said) in [
            ("dibs", true, true),
            ("dibs", false, false),
            ("yw", true, false),
        ] {
            let mut names = OldNames {
                notices: Vec::new(),
            };
            names.add_renamed(started_as, terminal);
            let renamed = names
                .notices
                .iter()
                .filter(|notice| notice.contains("dibs is now called yw"))
                .count();
            assert_eq!(
                renamed,
                usize::from(said),
                "{started_as}, terminal: {terminal}"
            );
        }
    }
}
