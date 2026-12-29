//! The setup that a file of run settings says.

use std::collections::BTreeMap;
use std::fmt::Display;

use time::Duration;

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::run::agents::AgentWord;
use yw_domain::run::setup::{
    OwnTemplate, RunSetup, SetAgent, SetBase, SetProfile, SetProgram, SetPullRequest, SetupDigest,
};
use yw_run::AgentProfile;
use yw_settings_text::sha256_of;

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
/// their profiles moves: how long each agent may take, and a program that yw does not know. It travels
/// openly, so it does not move with what else is not shown: whoever has it could try guesses on it.
pub(super) fn digest(file: &RunFile, setup: &RunSetup) -> Result<SetupDigest, SettingsError> {
    let form = |error: &dyn Display| SettingsError::Form(error.to_string());
    let settings = &file.settings;
    let usual = (
        beside(&settings.implementer, &settings.implementer_profile),
        beside(&settings.reviewer, &settings.reviewer_profile),
    );
    let profiles = file.roles().iter().map(|(name, roles)| {
        let [implementer, reviewer] = [&roles.implementer, &roles.reviewer].map(|role| {
            let role = role.as_ref();
            role.map(|role| beside(&role.program, &role.options))
        });
        (name, (implementer, reviewer))
    });
    let profiles: BTreeMap<_, _> = profiles.collect();
    let digest = sha256_of(&(setup, usual, profiles)).map_err(|error| form(&error))?;
    SetupDigest::parse(&digest).map_err(|error| form(&error))
}

/// What the digest tells of an agent beside the setup: its program as the file names it, and how long it may
/// take.
fn beside<'a>(
    program: &'a Option<String>,
    options: &AgentProfile,
) -> (Option<&'a str>, Option<Duration>) {
    (program.as_deref(), options.timeout)
}

fn agent(program: Option<&str>, options: &AgentProfile, catalogue: &Catalogue) -> SetAgent {
    let program = program.map_or(SetProgram::Any, |name| {
        let mut offered = catalogue.offered().map(|program| &program.id);
        let known = offered.find(|id| id.as_str() == name);
        known.map_or(SetProgram::Unknown, |id| SetProgram::Named(id.clone()))
    });
    let word = |word: &Option<String>| word.as_deref().and_then(|word| AgentWord::parse(word).ok());
    SetAgent {
        program,
        model: word(&options.model),
        effort: word(&options.reasoning_effort),
        is_timed: options.timeout.is_some(),
        has_variables: !options.environment.is_empty(),
        has_tool_servers: !options.tool_servers.is_empty(),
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
