//! The file the run settings are read from, with what a run chooses from when it starts: the profiles,
//! which are other agents for its two roles, and the pipelines.

use std::collections::BTreeMap;

use serde::Deserialize;

use yw_domain::run::agents::{ProfileName, Profiles};
use yw_run::AgentProfile;

use super::choice::Pipelines;
use super::{File, ProfileTable, RunSettings, SettingsError};

/// What the file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFile {
    /// How a run works that names no profile.
    pub settings: RunSettings,
    profiles: BTreeMap<ProfileName, Roles>,
    pipelines: Result<Pipelines, SettingsError>,
}

/// The agents of a profile; `None` for a role it leaves as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Roles {
    implementer: Option<Role>,
    reviewer: Option<Role>,
}

/// The agent a profile gives a role.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Role {
    /// The program; `None` for the one the role has without the profile.
    program: Option<String>,
    options: AgentProfile,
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

/// The table of one profile.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RolesTable {
    implementer: Option<String>,
    reviewer: Option<String>,
    implementer_profile: Option<ProfileTable>,
    reviewer_profile: Option<ProfileTable>,
}

impl RolesTable {
    fn parse(self, name: &ProfileName) -> Result<Roles, SettingsError> {
        let table = format!("run.profiles.{name}");
        let role = |program: Option<String>,
                    options: Option<ProfileTable>,
                    role|
         -> Result<Option<Role>, SettingsError> {
            if program.is_none() && options.is_none() {
                return Ok(None);
            }
            let options = options.unwrap_or_default().parse(&table, role)?;
            Ok(Some(Role { program, options }))
        };
        let roles = Roles {
            implementer: role(self.implementer, self.implementer_profile, "implementer")?,
            reviewer: role(self.reviewer, self.reviewer_profile, "reviewer")?,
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

    /// Parses the file's text.
    ///
    /// # Errors
    /// [`SettingsError`] naming the first rule broken. One that what it says of pipelines breaks is told
    /// by [`Self::pipelines`].
    pub fn parse(text: &str) -> Result<Self, SettingsError> {
        let file: File = toml::from_str(text)
            .map_err(|error| SettingsError::Form(error.message().to_owned()))?;
        let mut table = file.run.ok_or(SettingsError::NoChecks)?;
        let profiles = std::mem::take(&mut table.profiles);
        if profiles.len() > Profiles::MAX {
            return Err(SettingsError::ManyProfiles);
        }
        let profiles = profiles.into_iter().map(|(name, roles)| {
            let roles = roles.parse(&name)?;
            Ok((name, roles))
        });
        let pipelines = Pipelines::read(table.pipeline.take(), table.pipelines.take());
        Ok(Self {
            pipelines,
            profiles: profiles.collect::<Result<_, SettingsError>>()?,
            settings: RunSettings::of(table)?,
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

    /// The names of the profiles, in their order.
    pub fn profiles(&self) -> impl Iterator<Item = &ProfileName> {
        self.profiles.keys()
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
}
