//! What a run keeps of how it works: the settings as they were read, which its record holds.

use std::iter;

use serde::{Deserialize, Serialize};

use yw_domain::run::agents::ProfileName;
use yw_domain::run::copied::CopiedPaths;
use yw_domain::run::setup::{BranchPrefix, RunRole, TemplateText};
use yw_domain::run::tools::{AgentPlace, AgentVariables};
use yw_domain::run::wishes::ChosenAgents;
use yw_run::{AgentProfile, ExecutorName, Limits};

use super::{CiSettings, ExecutorSettings, ExtensionSource, ProjectCheck, RunLabels, ViewCommand};

/// How runs work in one repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSettings {
    /// The host that implements; whichever is installed when none is named.
    pub implementer: Option<String>,
    /// The host that reviews; another than the implementer when one is installed and none is named.
    pub reviewer: Option<String>,
    /// Overrides given only to the implementer.
    pub implementer_profile: AgentProfile,
    /// Overrides given only to the independent reviewer.
    pub reviewer_profile: AgentProfile,
    /// The profile whose agents these are, in place of those the file names for every run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<ProfileName>,
    /// Whose agent does the work since the person of the run chose another; `None` while it is the one it
    /// began with. The reviewer is that of [`Self::profile`] all the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<ChosenAgents>,
    /// Where this run must get its worktree.
    #[serde(default)]
    pub worktree: WorktreeMode,
    /// What one run may take.
    pub limits: Limits,
    /// The ref a run's branch starts from and is published against.
    pub base: String,
    /// The commands an agent may run beside the checks' own.
    pub commands: Vec<String>,
    /// The environment variables its commands get beside the ones every run passes on.
    pub variables: Vec<String>,
    /// The files that git does not keep and every tree of a run gets from the checkout, before
    /// anything runs in it.
    #[serde(default, skip_serializing_if = "CopiedPaths::is_empty")]
    pub copy: CopiedPaths,
    /// Trusted setup commands, run in the assigned tree before starting an agent.
    pub prepare: Vec<CheckCommand>,
    /// What cleans up after a tree before it goes: whatever `prepare` made that is not in the tree.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clean_up: Vec<CheckCommand>,
    /// What judges the work, in the order it runs: one check at least.
    pub checks: Vec<ProjectCheck>,
    /// The programs that are plugged in, which the checks and the executors name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<ExtensionSource>,
    /// The places beside this machine that commands of the run can run in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub executors: Vec<ExecutorSettings>,
    /// Trusted external evidence checks, run outside the assigned tree before a push.
    pub before_push: Vec<CheckCommand>,
    /// What shows how something looks before the work and after it, in the order it is taken.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<ViewCommand>,
    /// Add a non-closing GitHub issue reference for every linked item to generated commits.
    #[serde(default)]
    pub refs: bool,
    /// Optional pull request and verified issue labels.
    #[serde(default)]
    pub labels: RunLabels,
    /// Whether the item's title and the implementer's own account of the work go into the pull
    /// request and its commits, for everybody who can read the repository, and whether every member
    /// of the project reads the story of the change.
    #[serde(default)]
    pub describe: bool,
    /// How the run's pull request is opened.
    #[serde(default)]
    pub pull_request: PullRequestSettings,
    /// The person's own template, which the implementer's account of the work fills in place of the
    /// repository's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_template: Option<TemplateText>,
    /// What a run's branch begins with, in place of the handle of its member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_prefix: Option<BranchPrefix>,
    /// How the run waits for the forge's checks on its open pull request; it does not when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ci: Option<CiSettings>,
}

/// How a run opens its pull request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PullRequestSettings {
    /// Whether it opens as a draft, which a person marks ready for review.
    #[serde(default)]
    pub draft: bool,
    /// Whether the implementer's account of the work fills a template for pull requests: the
    /// person's own where the run has one, else the repository's.
    #[serde(default)]
    pub template: bool,
}

/// Which kind of worktree a run requires.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeMode {
    /// A separate branch and worktree for this run.
    #[default]
    Standalone,
    /// A worktree owned by this run through the pool.
    Pool,
}

/// A command of a stage, which succeeds when it exits with status 0.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckCommand {
    /// What a person calls it. No two commands of a stage have the same name.
    pub name: String,
    /// The command, run by `sh` at the top of the tree. One of `before_push` runs in a private directory
    /// outside it.
    pub command: String,
    /// The executor that it runs on, by its name in `[[run.executors]]`, and on this machine when none is
    /// named. A command of `before_push` names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<ExecutorName>,
}

impl RunSettings {
    /// Those of `issues` that a generated commit refers to: all, or none where the project does not
    /// want them in its commits.
    pub fn referred<'a>(&self, issues: &'a [u64]) -> &'a [u64] {
        if self.refs { issues } else { &[] }
    }

    /// The profile that the agent of this `role` has its options and its variables by; `None` for the
    /// usual agent.
    pub fn profile_of(&self, role: RunRole) -> Option<&ProfileName> {
        match (role, &self.chosen) {
            (RunRole::Implementer, Some(chosen)) => chosen.profile.as_ref(),
            (RunRole::Implementer, None) | (RunRole::Reviewer, _) => self.profile.as_ref(),
        }
    }

    /// The variables that the agents of a run by these settings are given, under the profile of each. The
    /// reviewer has none in a run that is not `reviewed`.
    pub fn variables(&self, reviewed: bool) -> AgentVariables {
        let reviewer = reviewed.then_some((RunRole::Reviewer, &self.reviewer_profile));
        iter::once((RunRole::Implementer, &self.implementer_profile))
            .chain(reviewer)
            .map(|(role, options)| {
                let profile = self.profile_of(role).cloned();
                (AgentPlace { profile, role }, options.environment.clone())
            })
            .collect()
    }
}
