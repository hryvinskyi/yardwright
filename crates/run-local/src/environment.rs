//! The environment an agent is started with, and the checks of its work, which run the code it
//! wrote.

use std::ffi::OsString;

use yw_run::RunKey;

/// What every such command gets of the environment yw was started with: who and where the
/// person is, their language, and where yw's own hooks find their settings. Everything else stays
/// behind, so a token somebody exported reaches neither an agent nor its code.
const PASSED: [&str; 17] = [
    "HOME",
    "PATH",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "TERM",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "XDG_CONFIG_HOME",
    "XDG_STATE_HOME",
    "XDG_CACHE_HOME",
    "XDG_DATA_HOME",
    "XDG_RUNTIME_DIR",
    "YW_CONFIG_DIR",
    "YW_STATE_DIR",
];

/// The variable that names the run to every command of it, the hooks of its agents included.
pub const RUN_VAR: &str = "YW_RUN";

/// What leaves git no way to sign in to a remote: no stored credential, no key, no question to a
/// person. Git's own commands on the tree work as ever.
const NO_REMOTE: [(&str, &str); 5] = [
    ("GIT_CONFIG_COUNT", "1"),
    ("GIT_CONFIG_KEY_0", "credential.helper"),
    ("GIT_CONFIG_VALUE_0", ""),
    ("GIT_SSH_COMMAND", "false"),
    ("GIT_TERMINAL_PROMPT", "0"),
];

/// The environment yw was started with, and what of it a run's commands get.
pub struct Environment<'a> {
    own: &'a dyn Fn(&str) -> Option<OsString>,
    also: &'a [String],
}

impl<'a> Environment<'a> {
    /// An environment read through `own`, of which these commands also get the variables named in `also`:
    /// what the person's configuration says their tools need.
    pub fn new(own: &'a dyn Fn(&str) -> Option<OsString>, also: &'a [String]) -> Self {
        Self { own, also }
    }

    /// The caller's environment, before repository-selected variables are applied.
    pub(crate) fn operator(&self) -> &dyn Fn(&str) -> Option<OsString> {
        self.own
    }

    /// The whole environment of a command of `run` that itself needs the variables `needs`.
    pub(crate) fn of_command(&self, run: &RunKey, needs: &[&str]) -> Vec<(String, OsString)> {
        let passed = PASSED
            .into_iter()
            .chain(needs.iter().copied())
            .chain(self.also.iter().map(String::as_str))
            .filter_map(|name| Some((name.to_owned(), (self.own)(name)?)));
        let set = NO_REMOTE
            .into_iter()
            .chain([(RUN_VAR, run.as_str())])
            .map(|(name, value)| (name.to_owned(), OsString::from(value)));
        passed.chain(set).collect()
    }
}
