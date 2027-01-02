//! The environment an agent is started with, and the checks of its work, which run the code it
//! wrote.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};

use yw_candidate::CandidateId;
use yw_domain::run::tools::PASSED_ON;
use yw_run::RunKey;

use crate::settings::AgentEnvironment;

/// Where yw's own hooks find their settings, which every such command gets of the environment yw
/// was started with beside [`PASSED_ON`]. Everything else stays behind, so a token somebody
/// exported reaches neither an agent nor its code.
const OF_HOOKS: [&str; 2] = ["YW_CONFIG_DIR", "YW_STATE_DIR"];

/// Where the program answers that holds the person's keys for ssh.
const KEYS_OF_SSH: &str = "SSH_AUTH_SOCK";

/// The variable that names the run to every command of it, the hooks of its agents included.
pub const RUN_VAR: &str = "YW_RUN";

/// The variable that tells the commands of a trial which candidate it is of.
pub const CANDIDATE_VAR: &str = "YW_CANDIDATE";

/// What stands for the key of a run where there is none. A program may rely on the form of one.
pub(crate) const NO_RUN: &str = "r-000000000000";

/// Whose work a command does, by the variable that says so to it.
#[derive(Debug, Clone, Copy)]
pub struct Owner<'a> {
    variable: &'static str,
    name: &'a str,
}

impl<'a> Owner<'a> {
    /// No run and no candidate. The variable of a run is there all the same.
    pub(crate) const NOBODY: Owner<'static> = Owner {
        variable: RUN_VAR,
        name: NO_RUN,
    };

    /// The run of this key.
    pub fn run(key: &'a RunKey) -> Self {
        Self {
            variable: RUN_VAR,
            name: key.as_str(),
        }
    }

    /// The candidate of this name.
    pub(crate) fn candidate(id: &'a CandidateId) -> Self {
        Self {
            variable: CANDIDATE_VAR,
            name: id.as_str(),
        }
    }

    /// The variable and what it holds.
    pub(crate) const fn variable(self) -> (&'static str, &'a str) {
        (self.variable, self.name)
    }
}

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
    own: &'a (dyn Fn(&str) -> Option<OsString> + Sync),
    also: &'a [String],
}

impl<'a> Environment<'a> {
    /// An environment read through `own`, of which these commands also get the variables named in
    /// `also`: what the person's configuration says their tools need.
    pub fn new(own: &'a (dyn Fn(&str) -> Option<OsString> + Sync), also: &'a [String]) -> Self {
        Self { own, also }
    }

    /// The caller's environment, before repository-selected variables are applied.
    pub(crate) fn operator(&self) -> &dyn Fn(&str) -> Option<OsString> {
        self.own
    }

    /// Whether the person's configuration names the variable.
    pub(crate) fn names(&self, name: &str) -> bool {
        self.also.iter().any(|also| also == name)
    }

    /// What the terminal has of a variable that the person's configuration names; `None` for any
    /// other.
    pub(crate) fn named(&self, name: &str) -> Option<OsString> {
        self.names(name).then(|| (self.own)(name)).flatten()
    }

    /// The whole environment of a command of `owner` that is no agent.
    pub(crate) fn of_command(&self, owner: Owner<'_>) -> Vec<(String, OsString)> {
        self.of_agent(owner, &[], &AgentEnvironment::default())
    }

    /// The variables that a command of `owner` is given which runs in another place than this machine: those
    /// that the person's configuration names, what yw sets, and `also` its own. What the terminal has beside
    /// that says how things are here. Names the one that holds something other than text.
    pub(crate) fn elsewhere(
        &self,
        owner: Owner<'_>,
        also: &[(&str, &OsStr)],
    ) -> Result<BTreeMap<String, String>, String> {
        let named = self.also.iter();
        let named = named.filter_map(|name| Some((name.clone(), (self.own)(name)?)));
        let own = also
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
        named
            .chain(set_by_yw(owner))
            .chain(own)
            .map(|(name, value)| match value.into_string() {
                Ok(value) => Ok((name, value)),
                Err(_) => Err(name),
            })
            .collect()
    }

    /// The whole environment of an agent of `owner` whose program itself needs the variables
    /// `needs`, and which is `given` others. A later one of the same name counts: what the agent is
    /// given wins over the terminal, and what yw sets over both.
    pub(crate) fn of_agent(
        &self,
        owner: Owner<'_>,
        needs: &[&str],
        given: &AgentEnvironment,
    ) -> Vec<(String, OsString)> {
        let passed = PASSED_ON
            .into_iter()
            .chain(OF_HOOKS)
            .chain(needs.iter().copied())
            .chain(self.also.iter().map(String::as_str))
            .filter_map(|name| Some((name.to_owned(), (self.own)(name)?)));
        let given = given
            .iter()
            .map(|(name, value)| (name.to_string(), OsString::from(value.as_str())));
        passed.chain(given).chain(set_by_yw(owner)).collect()
    }

    /// The whole environment of a program that itself needs the variables `needs` and is asked
    /// something about itself.
    pub(crate) fn of_program(&self, needs: &[&str]) -> Vec<(String, OsString)> {
        let passed = PASSED_ON
            .into_iter()
            .chain(needs.iter().copied())
            .chain(self.also.iter().map(String::as_str));
        passed
            .filter_map(|name| Some((name.to_owned(), (self.own)(name)?)))
            .collect()
    }

    /// The whole environment of a command of the person's own that asks a remote for something. It
    /// runs no code of the work, so it may sign in there, and only the question for a password is
    /// left out.
    pub(crate) fn of_source(&self) -> Vec<(String, OsString)> {
        let passed = PASSED_ON
            .into_iter()
            .chain(OF_HOOKS)
            .chain([KEYS_OF_SSH])
            .chain(self.also.iter().map(String::as_str))
            .filter_map(|name| Some((name.to_owned(), (self.own)(name)?)));
        let silent = ("GIT_TERMINAL_PROMPT".to_owned(), OsString::from("0"));
        passed.chain([silent]).collect()
    }

    /// The whole environment of a program that is plugged in and does something for `owner`: what
    /// every command gets of the terminal, the variables that are `given` to it, and what yw sets.
    /// The variables of the person's configuration and the settings of yw's hooks are not among
    /// them.
    pub(crate) fn of_extension(
        &self,
        owner: Owner<'_>,
        given: &[String],
    ) -> Vec<(String, OsString)> {
        let passed = PASSED_ON
            .into_iter()
            .chain(given.iter().map(String::as_str))
            .filter_map(|name| Some((name.to_owned(), (self.own)(name)?)));
        passed.chain(set_by_yw(owner)).collect()
    }
}

/// What yw sets for every command of `owner`.
fn set_by_yw(owner: Owner<'_>) -> impl Iterator<Item = (String, OsString)> {
    NO_REMOTE
        .into_iter()
        .chain([owner.variable()])
        .map(|(name, value)| (name.to_owned(), OsString::from(value)))
}

#[cfg(test)]
#[path = "environment_tests.rs"]
mod tests;
