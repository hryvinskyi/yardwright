//! What the browser reads and changes of what agents are given beside their work: environment variables,
//! and tool servers, as the file of the run settings says them. Texts come in and go out here; nothing
//! reads or writes a file.

mod checking;
mod editing;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fmt;

use serde::Serialize;
use thiserror::Error;

use yw_domain::item::SendingKey;
use yw_domain::run::agents::AgentProgramName;
use yw_domain::run::commands::{StandingPart, WantedRow};
use yw_domain::run::setup::RunRole;
use yw_domain::run::tools::{
    AgentPlace, AgentVariables, FormValue, ServerIs, ShownVariables, StandingAgent, StandingTools,
    ToolServer, ToolServerName, ToolServers, ToolsDigest, ToolsFault, ToolsFieldRefused, ToolsPart,
    WantedTools, WantedVariable, bounds,
};
use yw_settings_text::{edited, sha256_of};

use crate::run_text::{ChangeRefused, Changed, Tables};
use crate::settings::{AgentEnvironment, RunFile};
use crate::setup::{Catalogue, ENVIRONMENT, TOOL_SERVERS, options_of, programs_of};

/// The keys that the form changes among the options of an agent, by the key of the options.
const GIVEN: [(&str, &[&str]); 2] = [
    (
        options_of(RunRole::Implementer),
        &[ENVIRONMENT, TOOL_SERVERS],
    ),
    (options_of(RunRole::Reviewer), &[ENVIRONMENT, TOOL_SERVERS]),
];

/// What agents are given with the text it stands in. What is printed of it does not show the text, as that
/// has the values of the variables in it.
#[derive(Clone, PartialEq, Eq)]
pub struct ToolsFile {
    text: String,
    says: Says,
    /// Whether the text has a key of the form, whether that says anything or not.
    has_keys: bool,
    variables: AgentVariables,
    standing: StandingTools,
    /// Whether all of it together is short enough for the form.
    is_shown_whole: bool,
}

/// Why a text of run settings cannot be shown in the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ToolsUnread {
    /// No run could follow it.
    #[error("run.toml cannot be used as it is")]
    Unusable,
    /// Even without what is shown in the file alone, it is longer than the form.
    #[error(
        "what run.toml gives agents here is longer than {} KiB, also without the variables and the tool servers themselves: change it in that file",
        bounds::MAX_BYTES / 1024
    )]
    Large,
}

/// What the file says, also beyond the bounds of the form.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Says {
    servers: Vec<ToolServer>,
    agents: BTreeMap<AgentPlace, Given>,
}

/// What an agent is given.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Given {
    environment: AgentEnvironment,
    servers: Vec<ToolServerName>,
}

/// An agent as it is digested.
#[derive(Serialize)]
struct DigestedAgent<'a> {
    agent: &'a AgentPlace,
    environment: Vec<(&'a str, FormValue)>,
    servers: &'a [ToolServerName],
}

impl fmt::Debug for ToolsFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ToolsFile")
            .field("says", &self.says)
            .finish_non_exhaustive()
    }
}

impl Given {
    /// Whether the variables are those of these `rows`.
    fn has_variables(&self, rows: &[WantedRow<WantedVariable>]) -> bool {
        self.environment == environment_of(rows)
    }
}

/// The variables of these `rows`.
fn environment_of(rows: &[WantedRow<WantedVariable>]) -> AgentEnvironment {
    let variables = rows
        .iter()
        .map(|row| (row.is.name.clone(), row.is.value.clone()));
    variables.collect()
}

impl Says {
    fn of(file: &RunFile) -> Self {
        let agents = file.agents().map(|(agent, environment, servers)| {
            let given = Given {
                environment: environment.clone(),
                servers: servers.iter().map(|server| server.name.clone()).collect(),
            };
            (agent.clone(), given)
        });
        Self {
            servers: file.tool_servers().to_vec(),
            agents: agents.collect(),
        }
    }

    /// The same made what is `wanted`.
    fn made(&self, wanted: &WantedTools) -> Self {
        let mut made = self.clone();
        if let Some(rows) = wanted.servers() {
            made.servers = rows.iter().map(|row| row.is.clone()).collect();
        }
        for wanted in wanted.agents() {
            let Some(given) = made.agents.get_mut(&wanted.agent) else {
                continue;
            };
            if let Some(rows) = &wanted.environment {
                given.environment = environment_of(rows);
            }
            if let Some(servers) = &wanted.servers {
                given.servers.clone_from(servers);
            }
        }
        made
    }

    /// Whether the tool servers are these.
    fn has_servers<'a>(&self, servers: impl ExactSizeIterator<Item = &'a ToolServer>) -> bool {
        self.servers.len() == servers.len()
            && self
                .servers
                .iter()
                .zip(servers)
                .all(|(is, other)| is_same(is, other))
    }

    /// Whether `other` is the same.
    fn is(&self, other: &Self) -> bool {
        self.has_servers(other.servers.iter()) && self.agents == other.agents
    }

    fn digest(&self) -> Option<ToolsDigest> {
        let agents = self.agents.iter().map(|(agent, given)| DigestedAgent {
            agent,
            environment: given
                .environment
                .iter()
                .map(|(name, value)| (name.as_str(), FormValue::from(value)))
                .collect(),
            servers: &given.servers,
        });
        let digest = sha256_of(&(&self.servers, agents.collect::<Vec<_>>())).ok()?;
        ToolsDigest::parse(&digest).ok()
    }

    /// As far as each part is within its bounds, with what the programs of the agents do not take.
    fn standing(&self, takes_no: &BTreeMap<AgentPlace, TakesNo>) -> Option<StandingTools> {
        let agents = self.agents.iter().map(|(agent, given)| {
            let environment = given.environment.iter();
            let environment = environment.map(|(name, value)| (name.clone(), value.clone()));
            let takes_no = takes_no.get(agent).cloned().unwrap_or_default();
            let gets_servers = match agent.role {
                RunRole::Implementer => true,
                RunRole::Reviewer => false,
            };
            StandingAgent {
                agent: agent.clone(),
                environment: ShownVariables::parse(environment.collect())
                    .map_or(StandingPart::InFile, StandingPart::Rows),
                servers: gets_servers.then(|| given.servers.clone()),
                takes_no_variables: takes_no.variables,
                takes_no_servers: takes_no.servers.filter(|_| gets_servers),
            }
        });
        Some(StandingTools {
            servers: ToolServers::parse(self.servers.clone())
                .map_or(StandingPart::InFile, StandingPart::Rows),
            agents: agents.collect(),
            digest: self.digest()?,
            made: Vec::new(),
        })
    }

    /// Hides every part of `standing` that says something.
    fn hide_in(&self, standing: &mut StandingTools) {
        if !self.servers.is_empty() {
            standing.servers = StandingPart::InFile;
        }
        for agent in &mut standing.agents {
            let given = self.agents.get(&agent.agent);
            if given.is_some_and(|given| given.environment.names().next().is_some()) {
                agent.environment = StandingPart::InFile;
            }
        }
    }
}

/// Whether two servers are the same. In what order the headers of one are written changes nothing.
fn is_same(server: &ToolServer, other: &ToolServer) -> bool {
    server.name == other.name
        && match (&server.is, &other.is) {
            (ServerIs::Program(is), ServerIs::Program(other)) => is == other,
            (ServerIs::Address(is), ServerIs::Address(other)) => {
                let [is_sent, other_is_sent] = [is, other].map(|address| {
                    let headers = address.headers().iter();
                    let headers = headers.map(|header| (header.name(), header.variable()));
                    headers.collect::<BTreeMap<_, _>>()
                });
                is.url() == other.url() && is_sent == other_is_sent
            }
            (ServerIs::Program(_), ServerIs::Address(_))
            | (ServerIs::Address(_), ServerIs::Program(_)) => false,
        }
}

/// The program of an agent, where that does not take one of the two.
#[derive(Clone, Default)]
struct TakesNo {
    variables: Option<AgentProgramName>,
    servers: Option<AgentProgramName>,
}

/// What the program of each agent does not take that `file` names.
fn takes_no(file: &RunFile, catalogue: &Catalogue) -> BTreeMap<AgentPlace, TakesNo> {
    let programs = programs_of(file, catalogue).into_iter();
    let takes_no = programs.map(|(agent, program)| {
        let name = &program.offered.name;
        let takes_no = TakesNo {
            variables: (!program.takes.environment).then(|| name.clone()),
            servers: (!program.takes.tool_servers).then(|| name.clone()),
        };
        (agent, takes_no)
    });
    takes_no.collect()
}

/// Whether the form holds all of this.
fn is_short(standing: &StandingTools) -> bool {
    serde_json::to_vec(standing).is_ok_and(|body| body.len() <= bounds::MAX_BYTES)
}

/// Whether the table `run` has a key of the form.
fn has_keys(run: &toml::Table) -> bool {
    let is_given = |table: &toml::Table| {
        GIVEN.iter().any(|(options, keys)| {
            let options = table.get(*options).and_then(toml::Value::as_table);
            options.is_some_and(|options| keys.iter().any(|key| options.contains_key(*key)))
        })
    };
    let profiles = run.get("profiles").and_then(toml::Value::as_table);
    let profiles = profiles.into_iter().flat_map(toml::Table::values);
    run.contains_key(TOOL_SERVERS)
        || is_given(run)
        || profiles.filter_map(toml::Value::as_table).any(is_given)
}

/// What `text` says beside what the form changes.
fn rest_of(text: &str) -> Option<Tables> {
    let changed = |keys| Changed {
        keys,
        within: &GIVEN,
    };
    let mut rest = Tables::of(text)?.without(&changed(&[TOOL_SERVERS]));
    if let Some(profiles) = rest.run.get_mut("profiles") {
        for profile in profiles.as_table_mut()?.iter_mut().map(|(_, table)| table) {
            let table = std::mem::take(profile.as_table_mut()?);
            *profile = toml::Value::Table(changed(&[]).rest_of(table));
        }
    }
    Some(rest)
}

impl ToolsFile {
    /// What agents are given by the `text` of the run settings, on a machine with this `catalogue`.
    ///
    /// # Errors
    /// [`ToolsUnread`] when no run could follow the text, and when the form cannot hold what it says.
    pub fn read(text: String, catalogue: &Catalogue) -> Result<Self, ToolsUnread> {
        let file = RunFile::parse(&text).map_err(|_| ToolsUnread::Unusable)?;
        let run = Tables::of(&text).ok_or(ToolsUnread::Unusable)?.run;
        let says = Says::of(&file);
        let standing = says.standing(&takes_no(&file, catalogue));
        let mut standing = standing.ok_or(ToolsUnread::Unusable)?;
        let is_shown_whole = is_short(&standing);
        if !is_shown_whole {
            says.hide_in(&mut standing);
            if !is_short(&standing) {
                return Err(ToolsUnread::Large);
            }
        }
        Ok(Self {
            has_keys: has_keys(&run),
            variables: file.variables(),
            text,
            says,
            standing,
            is_shown_whole,
        })
    }

    /// The text of the run settings.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// What tells whether agents are still given this.
    pub const fn digest(&self) -> &ToolsDigest {
        &self.standing.digest
    }

    /// What agents are given, as the form shows it, with the changes that were `made` last.
    pub fn standing(&self, made: Vec<SendingKey>) -> StandingTools {
        StandingTools {
            made,
            ..self.standing.clone()
        }
    }

    /// The variables of the agents of every run that can begin by it: see [`RunFile::variables`].
    pub const fn variables(&self) -> &AgentVariables {
        &self.variables
    }

    /// Whether the tool servers are those of `other`, and every agent is given the same of them.
    pub fn has_servers_of(&self, other: &Self) -> bool {
        self.says.has_servers(other.says.servers.iter())
            && self.agrees_with(other, |is, other| is.servers == other.servers)
    }

    /// Whether every agent has the variables that it has in `other`, with their values.
    pub fn has_variables_of(&self, other: &Self) -> bool {
        self.agrees_with(other, |is, other| is.environment == other.environment)
    }

    fn agrees_with(&self, other: &Self, is_same: impl Fn(&Given, &Given) -> bool) -> bool {
        let (is, other) = (&self.says.agents, &other.says.agents);
        is.len() == other.len()
            && is
                .iter()
                .all(|(agent, given)| other.get(agent).is_some_and(|other| is_same(given, other)))
    }

    /// Whether `other` has a key of what agents are given, and this one has none: a yw that knows no such
    /// key reads this file and not the other.
    pub const fn lacks_keys_of(&self, other: &Self) -> bool {
        other.has_keys && !self.has_keys
    }

    /// This file with the agents given what is `wanted`, asked for by a person who was shown what `seen`
    /// tells.
    ///
    /// # Errors
    /// [`ChangeRefused`] when it was changed since, when something cannot be so, and when the text cannot
    /// be changed alone.
    pub fn changed(
        &self,
        seen: &ToolsDigest,
        wanted: &WantedTools,
        catalogue: &Catalogue,
    ) -> Result<Self, ChangeRefused<ToolsFieldRefused>> {
        if seen != self.digest() {
            return Err(ChangeRefused::Changed);
        }
        self.can_be(wanted)?;
        let text = edited(&self.text, |document| {
            editing::edit(document, &self.says, wanted)
        })
        .map_err(ChangeRefused::of_text)?;
        let large = ToolsFieldRefused::whole(ToolsPart::Form, None, ToolsFault::Large);
        let next = Self::read(text, catalogue).map_err(|why| match why {
            ToolsUnread::Unusable => ChangeRefused::Unsafe,
            ToolsUnread::Large => large.into(),
        })?;
        if !self.is_changed_alone(&next, wanted) {
            return Err(ChangeRefused::Unsafe);
        }
        // The person could not take back in the form what they made too large in it.
        if self.is_shown_whole && !next.is_shown_whole {
            return Err(large.into());
        }
        Ok(next)
    }

    /// Whether `next` says what is `wanted`, and beside it just what this one says.
    fn is_changed_alone(&self, next: &Self, wanted: &WantedTools) -> bool {
        self.says.made(wanted).is(&next.says)
            && rest_of(&self.text).is_some_and(|before| rest_of(&next.text) == Some(before))
    }
}
