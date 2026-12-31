//! What a person wants the setup of a machine to be: as they typed it, and as it holds together.

use std::collections::BTreeSet;
use std::fmt::Display;

use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use super::place::{AgentField, FieldRefused, RunRole, SetupPlace};
use super::{BranchPrefix, ProgramId, TemplateText, TemplateUse};
use crate::radar::BranchName;
use crate::run::agents::{AgentWord, ProfileName, Profiles};
use crate::run::pipeline::PipelineName;

/// A field that is `null` for nothing and is never left out.
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    field: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(field)
}

/// An agent as it was typed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentDraft {
    /// The program; `None` for one that is installed.
    #[serde(deserialize_with = "nullable")]
    pub program: Option<String>,
    /// The model; `None` for the program's own choice.
    #[serde(deserialize_with = "nullable")]
    pub model: Option<String>,
    /// How much it reasons; `None` for the program's own choice.
    #[serde(deserialize_with = "nullable")]
    pub effort: Option<String>,
}

/// The agent that a profile gives a role, as it was typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleDraft {
    /// The one the file gives it.
    Kept,
    /// None: the role stays as it is without the profile.
    Left,
    /// This one.
    Agent(AgentDraft),
}

/// A profile as it was typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileDraft {
    /// Its name.
    pub name: String,
    /// The profile of the file it is made of, which it takes the place of unless another one of the
    /// list has that name; `None` for a new one.
    #[serde(deserialize_with = "nullable")]
    pub was: Option<String>,
    /// The agent that does the work.
    pub implementer: RoleDraft,
    /// The one that reviews it.
    pub reviewer: RoleDraft,
}

/// What pull requests look like, as it was chosen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PullRequestDraft {
    /// Whether the title of the item and the account of the work go into it.
    pub describe: bool,
    /// Whether it opens as a draft.
    pub draft: bool,
    /// The template its text fills.
    pub template: TemplateUse,
    /// The person's own template; `None` to leave its file as it is.
    #[serde(deserialize_with = "nullable")]
    pub own_template: Option<String>,
}

/// The setup a person wants, as they typed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupDraft {
    /// The agent that does the work; `None` to leave it as the file has it.
    #[serde(deserialize_with = "nullable")]
    pub implementer: Option<AgentDraft>,
    /// The one that reviews it; `None` to leave it as the file has it.
    #[serde(deserialize_with = "nullable")]
    pub reviewer: Option<AgentDraft>,
    /// Every profile there is to be.
    pub profiles: Vec<ProfileDraft>,
    /// The pipeline; `None` to leave it as the file has it.
    #[serde(deserialize_with = "nullable")]
    pub pipeline: Option<String>,
    /// The branch the work begins from; `None` to leave it as the file has it.
    #[serde(deserialize_with = "nullable")]
    pub base: Option<String>,
    /// What branches begin with; `None` for the member's handle.
    #[serde(deserialize_with = "nullable")]
    pub branch_prefix: Option<String>,
    /// What pull requests look like.
    pub pull_request: PullRequestDraft,
}

/// An agent that is wanted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WantedAgent {
    /// The program; `None` for one that is installed.
    pub program: Option<ProgramId>,
    /// The model; `None` for the program's own choice.
    pub model: Option<AgentWord>,
    /// How much it reasons; `None` for the program's own choice.
    pub effort: Option<AgentWord>,
}

/// The agent that a profile is to give a role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WantedRole {
    /// The one the file gives it.
    Kept,
    /// None: the role stays as it is without the profile.
    Left,
    /// This one.
    Agent(WantedAgent),
}

/// A profile that is wanted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedProfile {
    /// Its name.
    pub name: ProfileName,
    /// The profile of the file it is made of; `None` for a new one.
    pub was: Option<ProfileName>,
    /// The agent that does the work.
    pub implementer: WantedRole,
    /// The one that reviews it.
    pub reviewer: WantedRole,
}

/// What pull requests are to look like.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedPullRequest {
    /// Whether the title of the item and the account of the work go into it.
    pub describe: bool,
    /// Whether it opens as a draft.
    pub draft: bool,
    /// The template its text fills, which only a description does.
    pub template: TemplateUse,
    /// The person's own template; `None` to leave its file as it is.
    pub own_template: Option<TemplateText>,
}

/// The setup a person wants. It holds together by itself; whether the machine can work so is the
/// machine's to say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SetupDraft", into = "SetupDraft")]
pub struct WantedSetup {
    /// The agent that does the work; `None` to leave it as the file has it.
    pub implementer: Option<WantedAgent>,
    /// The one that reviews it; `None` to leave it as the file has it.
    pub reviewer: Option<WantedAgent>,
    /// Every profile there is to be, each of another name.
    pub profiles: Vec<WantedProfile>,
    /// The pipeline; `None` to leave it as the file has it.
    pub pipeline: Option<PipelineName>,
    /// The branch the work begins from; `None` to leave it as the file has it.
    pub base: Option<BranchName>,
    /// What branches begin with; `None` for the member's handle.
    pub branch_prefix: Option<BranchPrefix>,
    /// What pull requests look like.
    pub pull_request: WantedPullRequest,
}

/// Why the parts of a setup do not go together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SetupError {
    /// A profile that is made of none is to keep an agent.
    #[error("a new profile has no agent to keep")]
    NothingToKeep,
    /// A profile that changes nothing.
    #[error("a profile names an agent for one of the two roles at least")]
    EmptyProfile,
    /// Two profiles of one name.
    #[error("another profile has this name")]
    NameTaken,
    /// More profiles than a machine has.
    #[error("there are {} profiles at most", Profiles::MAX)]
    TooManyProfiles,
    /// A template that nothing fills.
    #[error("a template is filled by the description of the work, which is off")]
    Undescribed,
}

/// What `parse` makes of a text, if there is one.
fn read<T, E: Display>(
    field: SetupPlace,
    text: Option<&str>,
    parse: impl FnOnce(&str) -> Result<T, E>,
) -> Result<Option<T>, FieldRefused> {
    text.map(parse)
        .transpose()
        .map_err(|why| FieldRefused::new(field, &why))
}

impl AgentDraft {
    fn parse(&self, role: &SetupPlace) -> Result<WantedAgent, FieldRefused> {
        let at = |field| role.clone().of(field);
        let (model, effort) = (self.model.as_deref(), self.effort.as_deref());
        Ok(WantedAgent {
            program: read(
                at(AgentField::Program),
                self.program.as_deref(),
                ProgramId::parse,
            )?,
            model: read(at(AgentField::Model), model, AgentWord::parse)?,
            effort: read(at(AgentField::Effort), effort, AgentWord::parse)?,
        })
    }
}

impl RoleDraft {
    fn parse(&self, role: &SetupPlace, is_new: bool) -> Result<WantedRole, FieldRefused> {
        match self {
            Self::Kept if is_new => {
                Err(FieldRefused::new(role.clone(), &SetupError::NothingToKeep))
            }
            Self::Kept => Ok(WantedRole::Kept),
            Self::Left => Ok(WantedRole::Left),
            Self::Agent(agent) => agent.parse(role).map(WantedRole::Agent),
        }
    }
}

impl ProfileDraft {
    fn parse(&self, index: usize) -> Result<WantedProfile, FieldRefused> {
        let name = SetupPlace::profile_name(index);
        let was = read(name.clone(), self.was.as_deref(), ProfileName::parse)?;
        let role = |role| SetupPlace::role(Some(index), role);
        let profile = WantedProfile {
            name: ProfileName::parse(&self.name).map_err(|why| FieldRefused::new(name, &why))?,
            implementer: self
                .implementer
                .parse(&role(RunRole::Implementer), was.is_none())?,
            reviewer: self
                .reviewer
                .parse(&role(RunRole::Reviewer), was.is_none())?,
            was,
        };
        if [&profile.implementer, &profile.reviewer] == [&WantedRole::Left; 2] {
            return Err(FieldRefused::new(
                SetupPlace::profile(index),
                &SetupError::EmptyProfile,
            ));
        }
        Ok(profile)
    }
}

impl PullRequestDraft {
    fn parse(&self) -> Result<WantedPullRequest, FieldRefused> {
        if self.template != TemplateUse::None && !self.describe {
            return Err(FieldRefused::new(
                SetupPlace::template(),
                &SetupError::Undescribed,
            ));
        }
        let own = self.own_template.as_deref();
        Ok(WantedPullRequest {
            describe: self.describe,
            draft: self.draft,
            template: self.template,
            own_template: read(SetupPlace::own_template(), own, TemplateText::parse)?,
        })
    }
}

impl SetupDraft {
    /// The setup it describes.
    ///
    /// # Errors
    /// [`FieldRefused`] for the first field that cannot be so on any machine.
    pub fn parse(&self) -> Result<WantedSetup, FieldRefused> {
        let agent = |draft: &Option<AgentDraft>, role| {
            let role = SetupPlace::role(None, role);
            draft.as_ref().map(|agent| agent.parse(&role)).transpose()
        };
        if self.profiles.len() > Profiles::MAX {
            let place = SetupPlace::profiles();
            return Err(FieldRefused::new(place, &SetupError::TooManyProfiles));
        }
        let mut profiles = Vec::new();
        let mut names = BTreeSet::new();
        for (index, draft) in self.profiles.iter().enumerate() {
            let profile = draft.parse(index)?;
            if !names.insert(profile.name.clone()) {
                let name = SetupPlace::profile_name(index);
                return Err(FieldRefused::new(name, &SetupError::NameTaken));
            }
            profiles.push(profile);
        }
        let pipeline = self.pipeline.as_deref();
        let base = self.base.as_deref();
        let prefix = self.branch_prefix.as_deref();
        Ok(WantedSetup {
            implementer: agent(&self.implementer, RunRole::Implementer)?,
            reviewer: agent(&self.reviewer, RunRole::Reviewer)?,
            profiles,
            pipeline: read(SetupPlace::pipeline(), pipeline, PipelineName::parse)?,
            base: read(SetupPlace::base(), base, BranchName::parse)?,
            branch_prefix: read(SetupPlace::branch_prefix(), prefix, BranchPrefix::parse)?,
            pull_request: self.pull_request.parse()?,
        })
    }
}

impl TryFrom<SetupDraft> for WantedSetup {
    type Error = FieldRefused;

    fn try_from(draft: SetupDraft) -> Result<Self, Self::Error> {
        draft.parse()
    }
}

impl From<WantedAgent> for AgentDraft {
    fn from(agent: WantedAgent) -> Self {
        Self {
            program: agent.program.map(String::from),
            model: agent.model.map(String::from),
            effort: agent.effort.map(String::from),
        }
    }
}

impl From<WantedRole> for RoleDraft {
    fn from(role: WantedRole) -> Self {
        match role {
            WantedRole::Kept => Self::Kept,
            WantedRole::Left => Self::Left,
            WantedRole::Agent(agent) => Self::Agent(agent.into()),
        }
    }
}

impl From<WantedProfile> for ProfileDraft {
    fn from(profile: WantedProfile) -> Self {
        Self {
            name: profile.name.into(),
            was: profile.was.map(String::from),
            implementer: profile.implementer.into(),
            reviewer: profile.reviewer.into(),
        }
    }
}

impl From<WantedSetup> for SetupDraft {
    fn from(wanted: WantedSetup) -> Self {
        let WantedPullRequest {
            describe,
            draft,
            template,
            own_template,
        } = wanted.pull_request;
        Self {
            implementer: wanted.implementer.map(AgentDraft::from),
            reviewer: wanted.reviewer.map(AgentDraft::from),
            profiles: wanted
                .profiles
                .into_iter()
                .map(ProfileDraft::from)
                .collect(),
            pipeline: wanted.pipeline.map(String::from),
            base: wanted.base.map(String::from),
            branch_prefix: wanted.branch_prefix.map(String::from),
            pull_request: PullRequestDraft {
                describe,
                draft,
                template,
                own_template: own_template.map(String::from),
            },
        }
    }
}
