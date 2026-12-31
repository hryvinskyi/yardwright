//! What the browser reads and changes of how runs work: the agents, the pipeline, the branches and
//! the look of a pull request, as the file of the run settings says them and as the person's own
//! template is written. Texts come in and go out here; nothing reads or writes a file.

mod checking;
mod editing;
mod models;
mod reading;
mod rest;
#[cfg(test)]
mod tests;
mod works;

use std::collections::BTreeMap;

use yw_domain::radar::BranchName;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::pipeline::MachinePipelines;
use yw_domain::run::setup::{
    OfferedProgram, OwnTemplate, ReportedModel, RunRole, RunSetup, SetAgent, SetBase, SetProgram,
    SetupDigest, WantedAgent, WantedRole, WantedSetup,
};
use yw_domain::run::tools::{AgentPlace, FileGives};
use yw_run::Takes;
use yw_settings_text::edited;

use crate::run_text::ChangeRefused;
use crate::settings::{FileText, Roles, RunFile, SettingsError};
use crate::trees::Remotes;
use works::{Crew, HandedOn};

/// The key that says how long an agent may take for a command, among the options of its role.
const LIMIT: &str = "timeout";

/// The key of the environment variables that an agent is given, among the same options.
pub(crate) const ENVIRONMENT: &str = "environment";

/// The key of the tool servers that an agent is given, among the same options.
pub(crate) const TOOL_SERVERS: &str = "tool_servers";

/// The key of the options of a role's agent.
pub(crate) const fn options_of(role: RunRole) -> &'static str {
    match role {
        RunRole::Implementer => "implementer_profile",
        RunRole::Reviewer => "reviewer_profile",
    }
}

/// What a machine can work with, by which its setup is read and changed.
#[derive(Debug, Clone)]
pub struct Catalogue {
    /// The programs an agent can work in there.
    pub programs: Vec<MachineProgram>,
    /// The pipelines a run can follow there.
    pub pipelines: MachinePipelines,
    /// The remotes of the checkout.
    pub remotes: Remotes,
}

impl Catalogue {
    /// The programs as a page is told of them.
    pub fn offered(&self) -> impl Iterator<Item = &OfferedProgram> {
        self.programs.iter().map(|program| &program.offered)
    }
}

/// A program of a machine, with what no page is told of it.
#[derive(Debug, Clone)]
pub struct MachineProgram {
    /// It as a page is told of it, but for its models: those depend on the setup and on the runs.
    pub offered: OfferedProgram,
    /// What an agent in it can be given.
    pub takes: Takes,
    /// Whether it can be started there now.
    pub is_installed: bool,
}

/// The program that each agent works in which `file` names, by its place, on a machine with this
/// `catalogue`. One of which nobody can say it has none.
pub(crate) fn programs_of<'c>(
    file: &RunFile,
    catalogue: &'c Catalogue,
) -> BTreeMap<AgentPlace, &'c MachineProgram> {
    let setup = reading::setup(file, OwnTemplate::Absent, catalogue);
    let agents = file.agents().filter_map(|(agent, ..)| {
        let profile = agent.profile.as_ref();
        let profile = profile.and_then(|name| setup.profiles.get(name));
        let program = Crew::as_set(&setup, profile).found(agent.role, catalogue)?;
        Some((agent.clone(), program))
    });
    agents.collect()
}

/// The setup of a machine with the texts it stands in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupFile {
    text: FileText,
    base: String,
    setup: RunSetup,
    roles: BTreeMap<ProfileName, Roles>,
    gives: FileGives,
    digest: SetupDigest,
}

impl SetupFile {
    /// The setup by the `text` of the run settings and the template the person keeps beside it.
    ///
    /// # Errors
    /// [`SettingsError`] when no run could follow the text.
    pub fn read(
        text: String,
        own_template: OwnTemplate,
        catalogue: &Catalogue,
    ) -> Result<Self, SettingsError> {
        let file = RunFile::parse(&text)?;
        let setup = reading::setup(&file, own_template, catalogue);
        let digest = reading::digest(&file, &setup)?;
        Ok(Self {
            text: text.into(),
            base: file.settings.base.clone(),
            setup,
            roles: file.roles().clone(),
            gives: file.gives(),
            digest,
        })
    }

    /// The text of the run settings.
    pub fn text(&self) -> &str {
        self.text.as_str()
    }

    /// What the work begins from, as the file names it.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// The setup.
    pub const fn setup(&self) -> &RunSetup {
        &self.setup
    }

    /// Whether its profiles are those of `other`, also in what no page is told of them.
    pub fn has_profiles_of(&self, other: &Self) -> bool {
        self.roles == other.roles
    }

    /// What it has for the agents of runs that go on by it.
    pub const fn gives(&self) -> &FileGives {
        &self.gives
    }

    /// The programs of the `catalogue` with the models that are known for each: those that this setup names
    /// for the agents that work in it, and then those `reported` in runs.
    pub fn programs(
        &self,
        catalogue: &Catalogue,
        reported: &[ReportedModel],
    ) -> Vec<OfferedProgram> {
        models::with_models(&self.setup, catalogue, reported)
    }

    /// What tells whether it is still this one.
    pub const fn digest(&self) -> &SetupDigest {
        &self.digest
    }

    /// This setup made the `wanted` one, asked for by a person who was shown the one `seen` tells.
    ///
    /// # Errors
    /// [`ChangeRefused`] when it was changed since, when the machine cannot work so, and when the text
    /// cannot be changed alone.
    pub fn changed(
        &self,
        seen: &SetupDigest,
        wanted: &WantedSetup,
        catalogue: &Catalogue,
    ) -> Result<Self, ChangeRefused> {
        if *seen != self.digest {
            return Err(ChangeRefused::Changed);
        }
        let base = checking::check(&self.setup, wanted, catalogue)?;
        let handed = HandedOn::by(&self.setup, wanted, catalogue);
        let text = edited(self.text(), |document| {
            editing::edit(document, &self.setup, wanted, base.as_deref(), &handed)
        })
        .map_err(ChangeRefused::of_text)?;
        let own_template = &wanted.pull_request.own_template;
        let own_template = own_template.clone().map(OwnTemplate::Text);
        let own_template =
            own_template.unwrap_or_else(|| self.setup.pull_request.own_template.clone());
        let next = Self::read(text, own_template, catalogue).map_err(|_| ChangeRefused::Unsafe)?;
        if next.setup.pipeline.is_none() && wanted.pipeline.is_some() {
            return Err(checking::pipelines_unusable().into());
        }
        let is_whole = says(&next.setup, wanted)
            && kept(&self.setup, &next.setup, wanted)
            && rest::is_kept(self.text(), next.text(), wanted, &handed);
        is_whole.then_some(next).ok_or(ChangeRefused::Unsafe)
    }
}

/// Whether `agent` is the one that is `wanted`.
fn is_agent(agent: &SetAgent, wanted: &WantedAgent) -> bool {
    let is_program = match (&agent.program, &wanted.program) {
        (SetProgram::Any, None) => true,
        (SetProgram::Named(program), Some(wanted)) => program == wanted,
        (SetProgram::Any, Some(_)) | (SetProgram::Named(_), None) | (SetProgram::Unknown, _) => {
            false
        }
    };
    is_program && agent.model == wanted.model && agent.effort == wanted.effort
}

/// The branch of a base.
const fn branch_of(base: &SetBase) -> Option<&BranchName> {
    match base {
        SetBase::Remote { branch, .. } | SetBase::Local(branch) => Some(branch),
        SetBase::InFile => None,
    }
}

/// Whether `setup` is what is `wanted`. What a profile is made of is not asked, nor is the agent of a
/// role that is to stay as it was.
fn says(setup: &RunSetup, wanted: &WantedSetup) -> bool {
    let is_role = |agent: Option<&SetAgent>, wanted: &WantedRole| match (agent, wanted) {
        (_, WantedRole::Kept) | (None, WantedRole::Left) => true,
        (Some(agent), WantedRole::Agent(wanted)) => is_agent(agent, wanted),
        (Some(_), WantedRole::Left) | (None, WantedRole::Agent(_)) => false,
    };
    let is_usual = |agent: &SetAgent, wanted: Option<&WantedAgent>| {
        wanted.is_none_or(|wanted| is_agent(agent, wanted))
    };
    let (pull_request, look) = (&setup.pull_request, &wanted.pull_request);
    is_usual(&setup.implementer, wanted.implementer.as_ref())
        && is_usual(&setup.reviewer, wanted.reviewer.as_ref())
        && setup.profiles.len() == wanted.profiles.len()
        && wanted.profiles.iter().all(|wanted| {
            setup.profiles.get(&wanted.name).is_some_and(|profile| {
                is_role(profile.implementer.as_ref(), &wanted.implementer)
                    && is_role(profile.reviewer.as_ref(), &wanted.reviewer)
            })
        })
        && (wanted.pipeline.is_none() || setup.pipeline == wanted.pipeline)
        && (wanted.base.is_none() || branch_of(&setup.base) == wanted.base.as_ref())
        && setup.branch_prefix == wanted.branch_prefix
        && pull_request.describe == look.describe
        && pull_request.draft == look.draft
        && pull_request.template == look.template
        && look
            .own_template
            .as_ref()
            .is_none_or(|text| pull_request.own_template == OwnTemplate::Text(text.clone()))
}

/// Whether every agent that was to stay as it was in `before` is that one in `after`.
fn kept(before: &RunSetup, after: &RunSetup, wanted: &WantedSetup) -> bool {
    wanted.profiles.iter().all(|wanted| {
        let was = wanted.was.as_ref().and_then(|was| before.profiles.get(was));
        let is = after.profiles.get(&wanted.name);
        let is_kept = |role: &WantedRole, was: Option<&Option<SetAgent>>, is| {
            *role != WantedRole::Kept || was == is
        };
        is_kept(
            &wanted.implementer,
            was.map(|profile| &profile.implementer),
            is.map(|profile| &profile.implementer),
        ) && is_kept(
            &wanted.reviewer,
            was.map(|profile| &profile.reviewer),
            is.map(|profile| &profile.reviewer),
        )
    })
}
