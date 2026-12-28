//! The setup that a file of run settings says.

use std::collections::BTreeMap;
use std::fmt::Display;

use sha2::{Digest as _, Sha256};
use time::Duration;

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::run::agents::{AgentWord, ProfileName};
use yw_domain::run::setup::{
    OwnTemplate, RunSetup, SetAgent, SetBase, SetProfile, SetProgram, SetPullRequest, SetupDigest,
};
use yw_run::AgentProfile;

use super::Catalogue;
use crate::settings::{RunFile, SettingsError};
use crate::trees::Remotes;

/// How long the agents of each profile may take; `None` for one without a limit.
pub(super) type Limits = BTreeMap<ProfileName, [Option<Duration>; 2]>;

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

/// How long the implementer and the reviewer of each profile may take.
pub(super) fn limits(file: &RunFile) -> Limits {
    let limits = file.roles().iter().map(|(name, roles)| {
        let roles = [&roles.implementer, &roles.reviewer];
        let limits = roles.map(|role| role.as_ref().and_then(|role| role.options.timeout));
        (name.clone(), limits)
    });
    limits.collect()
}

/// The digest of the `setup` that `file` says. It tells apart what a person is not shown and a change of
/// their profiles moves: how long each agent may take.
pub(super) fn digest(
    file: &RunFile,
    setup: &RunSetup,
    limits: &Limits,
) -> Result<SetupDigest, SettingsError> {
    let form = |error: &dyn Display| SettingsError::Form(error.to_string());
    let settings = &file.settings;
    let usual = [&settings.implementer_profile, &settings.reviewer_profile];
    let usual = usual.map(|options| options.timeout);
    let text = serde_json::to_vec(&(setup, usual, limits)).map_err(|error| form(&error))?;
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

/// Whether Git takes this `name` for something else than a branch, on a remote too.
pub(super) fn is_no_branch(name: &BranchName) -> bool {
    let name = name.as_str();
    name == "HEAD" || name.starts_with("refs/")
}

/// The base a file names. A name without a remote can be that of a commit as well.
pub(super) fn base(base: &str, remotes: &Remotes) -> SetBase {
    let (remote, branch) = remotes.split(base);
    let is_commit = CommitSha::parse(branch).is_ok();
    let remote = remote.map(|remote| BranchName::parse(&remote)).transpose();
    match (remote, BranchName::parse(branch)) {
        (Ok(Some(remote)), Ok(branch)) => SetBase::Remote { remote, branch },
        (Ok(None), Ok(branch)) if !is_commit && !is_no_branch(&branch) => SetBase::Local(branch),
        _ => SetBase::InFile,
    }
}
