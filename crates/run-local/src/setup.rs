//! What the browser reads and changes of how runs work: the agents, the pipeline, the branches and
//! the look of a pull request, as the file of the run settings says them and as the person's own
//! template is written. Texts come in and go out here; nothing reads or writes a file.

mod checking;
mod editing;
mod reading;
mod rest;
#[cfg(test)]
mod tests;

use thiserror::Error;

use yw_domain::radar::BranchName;
use yw_domain::run::pipeline::MachinePipelines;
use yw_domain::run::setup::{
    FieldRefused, OfferedProgram, OwnTemplate, RunRole, RunSetup, SetAgent, SetBase, SetProgram,
    SetupDigest, WantedAgent, WantedRole, WantedSetup,
};

use self::reading::Limits;
use crate::settings::{RunFile, SettingsError};
use crate::trees::Remotes;

/// The key that says how long an agent may take for a command, among the options of its role.
const LIMIT: &str = "timeout";

/// The key of the options of a role's agent.
const fn options_of(role: RunRole) -> &'static str {
    match role {
        RunRole::Implementer => "implementer_profile",
        RunRole::Reviewer => "reviewer_profile",
    }
}

/// What a machine can work with, by which its setup is read and changed.
#[derive(Debug, Clone)]
pub struct Catalogue {
    /// The programs an agent can work in there.
    pub programs: Vec<OfferedProgram>,
    /// The pipelines a run can follow there.
    pub pipelines: MachinePipelines,
    /// The remotes of the checkout.
    pub remotes: Remotes,
}

/// The setup of a machine with the texts it stands in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupFile {
    text: String,
    base: String,
    setup: RunSetup,
    limits: Limits,
    digest: SetupDigest,
}

/// Why a setup was not changed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ChangeRefused {
    /// It is no longer the one the person was shown.
    #[error("the run settings are no longer those that were shown")]
    Changed,
    /// This field cannot be so.
    #[error(transparent)]
    Field(#[from] FieldRefused),
    /// The editor writes every line with one kind of end.
    #[error(
        "run.toml ends some of its lines as on Windows and others not: give them all the same end"
    )]
    LineEnds,
    /// The file is written in a way in which the change would reach what is not to be changed.
    #[error("run.toml is written in a way that yw cannot change without touching the rest of it")]
    Unsafe,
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
        let limits = reading::limits(&file);
        let digest = reading::digest(&file, &setup, &limits)?;
        Ok(Self {
            text,
            base: file.settings.base,
            setup,
            limits,
            digest,
        })
    }

    /// The text of the run settings.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// What the work begins from, as the file names it.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// The setup.
    pub const fn setup(&self) -> &RunSetup {
        &self.setup
    }

    /// Whether its profiles are those of `other`, with how long their agents may take.
    pub fn has_profiles_of(&self, other: &Self) -> bool {
        self.setup.profiles == other.setup.profiles && self.limits == other.limits
    }

    /// What tells whether it is still this one.
    pub const fn digest(&self) -> &SetupDigest {
        &self.digest
    }

    /// This setup made the `wanted` one, asked for by a person who was shown the one `seen` tells.
    /// It is the same again when it says so already, whatever they were shown, and no profile is to be
    /// made of another or anew: a file that was changed does not say what its profiles were made of.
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
            let mut profiles = wanted.profiles.iter();
            let are_their_own = profiles.all(|one| one.was.as_ref() == Some(&one.name));
            let is_so = are_their_own && says(&self.setup, wanted);
            return is_so.then(|| self.clone()).ok_or(ChangeRefused::Changed);
        }
        let base = checking::check(&self.setup, wanted, catalogue)?;
        let text = editing::edited(&self.text, &self.setup, wanted, base.as_deref())?;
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
            && rest::is_kept(&self.text, &next.text, wanted);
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
