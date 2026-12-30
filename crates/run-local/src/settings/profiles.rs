//! The file the run settings are read from, with what a run chooses from when it starts: the profiles,
//! which are other agents for its two roles, and the pipelines.

use std::collections::BTreeMap;
use std::{iter, mem};

use serde::Deserialize;

use yw_domain::run::agents::{ProfileName, Profiles};
use yw_domain::run::setup::{RunRole, TemplateUse};
use yw_domain::run::tools::{AgentPlace, AgentVariables, ToolServer};
use yw_domain::run::wishes::ChosenAgents;
use yw_run::AgentProfile;

use super::choice::Pipelines;
use super::{
    AgentEnvironment, File, ProfileTable, RunSettings, SettingsError, agent_table, profile_table,
    tools,
};

/// What the file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFile {
    /// How a run works that names no profile. A template of the person's own is not in it, as that
    /// is no part of the file: see [`Self::template`].
    pub settings: RunSettings,
    template: TemplateUse,
    profiles: BTreeMap<ProfileName, Roles>,
    /// Those of every agent of the file, apart from the settings: a run is kept with its settings, and
    /// what a variable holds is written nowhere but in this file.
    environments: BTreeMap<AgentPlace, AgentEnvironment>,
    tool_servers: Vec<ToolServer>,
    pipelines: Result<Pipelines, SettingsError>,
}

/// The agents of a profile; `None` for a role it leaves as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Roles {
    pub(crate) implementer: Option<Role>,
    pub(crate) reviewer: Option<Role>,
}

impl Roles {
    const fn of(&self, role: RunRole) -> Option<&Role> {
        match role {
            RunRole::Implementer => self.implementer.as_ref(),
            RunRole::Reviewer => self.reviewer.as_ref(),
        }
    }
}

/// The agent a profile gives a role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Role {
    /// The program; `None` for the one the role has without the profile.
    pub(crate) program: Option<String>,
    pub(crate) options: AgentProfile,
}

impl Role {
    /// Puts the agent in the place of another. The other's options go with it, since a model of one
    /// program means nothing to the next.
    fn replace(&self, program: &mut Option<String>, options: &mut AgentProfile) {
        if let Some(named) = &self.program {
            *program = Some(named.clone());
        }
        options.clone_from(&self.options);
    }
}

/// Other agents for one run. It has one key at least. A role with neither a program nor options here keeps
/// the agent of `[run]`. Any other gets only the options said here, and the program of `[run]` when none is
/// named.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RolesTable {
    /// The name of the program that does the work.
    implementer: Option<String>,
    /// The name of the program that reviews.
    reviewer: Option<String>,
    /// The options of the agent that does the work.
    implementer_profile: Option<ProfileTable>,
    /// The options of the agent that reviews.
    reviewer_profile: Option<ProfileTable>,
}

impl RolesTable {
    /// The agents of the profile `name`, whose tables of options `read` reads.
    fn parse(
        self,
        name: &ProfileName,
        mut read: impl FnMut(AgentPlace, ProfileTable) -> Result<AgentProfile, SettingsError>,
    ) -> Result<Roles, SettingsError> {
        let mut agent = |program: Option<String>,
                         options: Option<ProfileTable>,
                         role|
         -> Result<Option<Role>, SettingsError> {
            if program.is_none() && options.is_none() {
                return Ok(None);
            }
            let profile = Some(name.clone());
            let options = read(AgentPlace { profile, role }, options.unwrap_or_default())?;
            Ok(Some(Role { program, options }))
        };
        let roles = Roles {
            implementer: agent(
                self.implementer,
                self.implementer_profile,
                RunRole::Implementer,
            )?,
            reviewer: agent(self.reviewer, self.reviewer_profile, RunRole::Reviewer)?,
        };
        if roles.implementer.is_none() && roles.reviewer.is_none() {
            return Err(SettingsError::EmptyProfile(name.clone()));
        }
        Ok(roles)
    }
}

impl RunFile {
    /// The name of the file, in yw's own directory of the repository's git directory.
    pub const NAME: &'static str = "run.toml";

    /// The name of the file beside it that holds the person's own template for pull requests.
    pub const OWN_TEMPLATE: &'static str = "pull_request.md";

    /// Parses the file's text.
    ///
    /// # Errors
    /// [`SettingsError`] naming the first rule broken. One that what it says of pipelines breaks is told
    /// by [`Self::pipelines`].
    pub fn parse(text: &str) -> Result<Self, SettingsError> {
        let file: File = toml::from_str(text)
            .map_err(|error| SettingsError::Form(error.message().to_owned()))?;
        let mut table = file.run.ok_or(SettingsError::NoChecks)?;
        let profiles = mem::take(&mut table.profiles);
        if profiles.len() > Profiles::MAX {
            return Err(SettingsError::ManyProfiles);
        }
        let servers = tools::servers(mem::take(&mut table.tool_servers))?;
        let mut environments = BTreeMap::new();
        let mut read = |place: AgentPlace, options: ProfileTable| {
            let (options, environment) = options.parse(&place, &servers)?;
            environments.insert(place, environment);
            Ok(options)
        };
        let profiles = profiles.into_iter().map(|(name, roles)| {
            let roles = roles.parse(&name, &mut read)?;
            Ok((name, roles))
        });
        let profiles = profiles.collect::<Result<_, SettingsError>>()?;
        let mut usual = |role, options: &mut ProfileTable| {
            let profile = None;
            read(AgentPlace { profile, role }, mem::take(options))
        };
        let implementer = usual(RunRole::Implementer, &mut table.implementer_profile)?;
        let reviewer = usual(RunRole::Reviewer, &mut table.reviewer_profile)?;
        let pipelines = Pipelines::read(table.pipeline.take(), table.pipelines.take());
        Ok(Self {
            template: table.pull_request.template()?,
            pipelines,
            profiles,
            settings: RunSettings::of(table, implementer, reviewer)?,
            environments,
            tool_servers: servers,
        })
    }

    /// Which pipeline a run follows that starts. One under way keeps its own, so nothing of it stands
    /// in the way when these cannot be used.
    ///
    /// # Errors
    /// The first rule that what the file says of them breaks.
    pub const fn pipelines(&self) -> Result<&Pipelines, &SettingsError> {
        self.pipelines.as_ref()
    }

    /// Which template the text of a pull request fills.
    pub const fn template(&self) -> TemplateUse {
        self.template
    }

    /// The names of the profiles, in their order.
    pub fn profiles(&self) -> impl Iterator<Item = &ProfileName> {
        self.profiles.keys()
    }

    /// The agents of every profile, as the file gives them.
    pub(crate) const fn roles(&self) -> &BTreeMap<ProfileName, Roles> {
        &self.profiles
    }

    /// The tool servers that an agent can be given.
    pub(crate) fn tool_servers(&self) -> &[ToolServer] {
        &self.tool_servers
    }

    /// Every agent that the file names, and those of the runs that name no profile, with what each is given
    /// of variables and of tool servers.
    pub(crate) fn agents(
        &self,
    ) -> impl Iterator<Item = (&AgentPlace, &AgentEnvironment, &[ToolServer])> {
        self.environments.iter().map(|(place, environment)| {
            let own = place
                .profile
                .as_ref()
                .and_then(|name| self.profiles.get(name)?.of(place.role));
            let usual = match place.role {
                RunRole::Implementer => &self.settings.implementer_profile,
                RunRole::Reviewer => &self.settings.reviewer_profile,
            };
            let options = own.map_or(usual, |role| &role.options);
            (place, environment, &*options.tool_servers)
        })
    }

    /// What the variables hold of the agent that has `role` in a run with `profile`, as the file says it
    /// now; `None` when it has no such profile.
    pub fn environment(
        &self,
        profile: Option<&ProfileName>,
        role: RunRole,
    ) -> Option<&AgentEnvironment> {
        self.environments.get(&self.place(profile, role)?)
    }

    /// The variables of both agents of a run that begins now, for each profile and for none. They are found
    /// by the profile of the run, as [`Self::environment`] finds them: a role that a profile leaves has
    /// those of the usual agent.
    pub fn variables(&self) -> AgentVariables {
        let profiles = iter::once(None).chain(self.profiles().map(Some));
        profiles
            .flat_map(|profile| {
                [RunRole::Implementer, RunRole::Reviewer].map(|role| (profile, role))
            })
            .map(|(profile, role)| {
                let environment = self.environment(profile, role);
                let names = environment.into_iter().flat_map(AgentEnvironment::names);
                let profile = profile.cloned();
                (AgentPlace { profile, role }, names.cloned().collect())
            })
            .collect()
    }

    /// The table that names that agent; that of the profile when the file has no such profile.
    pub(crate) fn table_of(&self, profile: Option<&ProfileName>, role: RunRole) -> String {
        self.place(profile, role)
            .map_or_else(|| profile_table(profile), |place| agent_table(&place))
    }

    /// Where the file names the agent that has `role` in a run with `profile`; `None` when it has no such
    /// profile.
    fn place(&self, profile: Option<&ProfileName>, role: RunRole) -> Option<AgentPlace> {
        let profile = match profile {
            Some(name) => {
                let given = self.profiles.get(name)?.of(role);
                given.map(|_| name.clone())
            }
            None => None,
        };
        Some(AgentPlace { profile, role })
    }

    /// How a run works with the agents of the profile `name`; nothing when the file names none so.
    pub fn with(&self, name: &ProfileName) -> Option<RunSettings> {
        let Roles {
            implementer,
            reviewer,
        } = self.profiles.get(name)?;
        let mut settings = self.settings.clone();
        if let Some(role) = implementer {
            role.replace(&mut settings.implementer, &mut settings.implementer_profile);
        }
        if let Some(role) = reviewer {
            role.replace(&mut settings.reviewer, &mut settings.reviewer_profile);
        }
        settings.profile = Some(name.clone());
        Some(settings)
    }

    /// How a run by `settings` works from here on, when its person has the `chosen` agents go on with it:
    /// the agent that does the work is theirs, as the file gives it now, and all else stays. A profile that
    /// names only a reviewer leaves the work to the usual agent. The same settings when that agent does
    /// the work already, and nothing when the file has no such profile.
    pub fn handed_over(
        &self,
        settings: &RunSettings,
        chosen: &ChosenAgents,
    ) -> Option<RunSettings> {
        let RunSettings {
            implementer,
            implementer_profile,
            ..
        } = match &chosen.profile {
            Some(name) => self.with(name)?,
            None => self.settings.clone(),
        };
        let works_already = settings.implementer == implementer
            && settings.implementer_profile == implementer_profile
            && settings.profile_of(RunRole::Implementer) == chosen.profile.as_ref();
        Some(if works_already {
            settings.clone()
        } else {
            RunSettings {
                implementer,
                implementer_profile,
                chosen: Some(chosen.clone()),
                ..settings.clone()
            }
        })
    }
}
