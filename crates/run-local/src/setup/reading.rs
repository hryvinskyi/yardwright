//! The setup that a file of run settings says.

use std::fmt::Display;

use sha2::{Digest as _, Sha256};

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::run::agents::AgentWord;
use yw_domain::run::setup::{
    OwnTemplate, RunSetup, SetAgent, SetBase, SetProfile, SetProgram, SetPullRequest, SetupDigest,
};
use yw_run::AgentProfile;

use super::Catalogue;
use crate::settings::{RunFile, SettingsError};
use crate::trees::{Remotes, is_no_branch};

/// What `file` says, with the template the person keeps beside it.
pub(super) fn setup(file: &RunFile, own_template: OwnTemplate, catalogue: &Catalogue) -> RunSetup {
    let settings = &file.settings;
    let agent = |program: &Option<String>, options| agent(program.as_deref(), options, catalogue);
    let profiles = file.roles().iter().map(|(name, roles)| {
        let implementer = roles.implementer.as_ref();
        let reviewer = roles.reviewer.as_ref();
        let profile = SetProfile {
            implementer: implementer.map(|role| agent(&role.program, &role.options)),
            reviewer: reviewer.map(|role| agent(&role.program, &role.options)),
        };
        (name.clone(), profile)
    });
    RunSetup {
        implementer: agent(&settings.implementer, &settings.implementer_profile),
        reviewer: agent(&settings.reviewer, &settings.reviewer_profile),
        profiles: profiles.collect(),
        pipeline: file.pipelines().ok().map(|led| led.otherwise().clone()),
        base: base(&settings.base, &catalogue.remotes),
        branch_prefix: settings.branch_prefix.clone(),
        pull_request: SetPullRequest {
            describe: settings.describe,
            draft: settings.pull_request.draft,
            template: file.template(),
            own_template,
        },
    }
}

/// The digest of the `setup` that `file` says. It tells apart what a person is not shown and a change of
/// their profiles moves: how long each agent may take, and a program that yw does not know.
pub(super) fn digest(file: &RunFile, setup: &RunSetup) -> Result<SetupDigest, SettingsError> {
    let form = |error: &dyn Display| SettingsError::Form(error.to_string());
    let settings = &file.settings;
    let implementer = (&settings.implementer, &settings.implementer_profile);
    let reviewer = (&settings.reviewer, &settings.reviewer_profile);
    let agents = (implementer, reviewer, file.roles());
    let text = serde_json::to_vec(&(setup, agents)).map_err(|error| form(&error))?;
    let digest: String = Sha256::digest(text)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    SetupDigest::parse(&digest).map_err(|error| form(&error))
}

fn agent(program: Option<&str>, options: &AgentProfile, catalogue: &Catalogue) -> SetAgent {
    let program = program.map_or(SetProgram::Any, |name| {
        let mut offered = catalogue.programs.iter().map(|program| &program.id);
        let known = offered.find(|id| id.as_str() == name);
        known.map_or(SetProgram::Unknown, |id| SetProgram::Named(id.clone()))
    });
    let word = |word: &Option<String>| word.as_deref().and_then(|word| AgentWord::parse(word).ok());
    SetAgent {
        program,
        model: word(&options.model),
        effort: word(&options.reasoning_effort),
        is_timed: options.timeout.is_some(),
    }
}

/// The base a file names. A name without a remote can be that of a commit as well.
pub(super) fn base(base: &str, remotes: &Remotes) -> SetBase {
    let (remote, branch) = remotes.split(base);
    let is_commit = CommitSha::parse(branch).is_ok();
    let remote = remote.map(|remote| BranchName::parse(&remote)).transpose();
    match (remote, BranchName::parse(branch)) {
        (Ok(Some(remote)), Ok(branch)) => SetBase::Remote { remote, branch },
        (Ok(None), Ok(branch)) if !is_commit && !is_no_branch(branch.as_str()) => {
            SetBase::Local(branch)
        }
        _ => SetBase::InFile,
    }
}
