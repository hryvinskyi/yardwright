//! How runs work in one repository: the `[run]` table of a file in the repository's git directory.
//!
//! The file names commands that run as the person. It lies where no branch can carry it, so those
//! commands are only ever the person's own.

mod choice;
mod ci;
mod environment;
mod labels;
mod profiles;
mod text;
mod tools;
mod views;

use std::collections::{BTreeMap, BTreeSet};
use std::iter;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::Duration;

use yw_domain::run::agents::{ProfileName, Profiles};
use yw_domain::run::copied::{CopiedPaths, CopiedPathsError};
use yw_domain::run::setup::{BranchPrefix, BranchPrefixError, RunRole, TemplateText, TemplateUse};
use yw_domain::run::tools::{AgentPlace, AgentVariables, ToolServer};
use yw_domain::run::view::{ViewName, ViewNameError};
use yw_domain::run::wishes::ChosenAgents;
use yw_domain::settings::parse_duration;
use yw_run::{AgentProfile, Limits, LimitsError, Money, ProfileError, StepCommand};

pub use choice::{LabelledPipeline, PipelineChoice, Pipelines};
use ci::CiTable;
pub use ci::{CiComment, CiSettings};
pub use environment::AgentEnvironment;
pub use labels::{LabelVerifier, RunLabels};
pub(crate) use profiles::Roles;
use profiles::RolesTable;
pub use profiles::RunFile;
pub(crate) use text::FileText;
use tools::ServerTable;
pub use tools::ToolsError;
pub use views::ViewCommand;
use views::ViewTable;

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
    pub checks: Vec<CheckCommand>,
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

/// How a run opens its pull request.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct PullRequestTable {
    /// Whether it opens as a draft, which a person marks ready for review.
    #[serde(default)]
    draft: bool,
    /// Which template the agent's account of the work fills: `true` for the repository's, `"own"` for
    /// yours in `.git/yw/pull_request.md`. It needs `describe = true`. None when not set.
    template: Option<TemplateValue>,
}

/// Which template the file names.
#[derive(Deserialize)]
#[serde(untagged)]
enum TemplateValue {
    Fills(bool),
    Whose(String),
}

impl PullRequestTable {
    /// Which template the text of a pull request fills.
    fn template(&self) -> Result<TemplateUse, SettingsError> {
        match &self.template {
            None | Some(TemplateValue::Fills(false)) => Ok(TemplateUse::None),
            Some(TemplateValue::Fills(true)) => Ok(TemplateUse::Repository),
            Some(TemplateValue::Whose(own)) if own == "own" => Ok(TemplateUse::Own),
            Some(TemplateValue::Whose(other)) => Err(SettingsError::WhichTemplate(other.clone())),
        }
    }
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
}

impl From<&StepCommand> for CheckCommand {
    fn from(of_a_step: &StepCommand) -> Self {
        Self {
            name: of_a_step.name.clone(),
            command: of_a_step.command.clone(),
        }
    }
}

/// Why the settings cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SettingsError {
    /// The text is not the table asked for.
    #[error("{0}")]
    Form(String),
    /// There is no `[run]` table, or it names no check.
    #[error(
        "run: checks is required: a [[run.checks]] table with a name and a command for each thing \
         that says whether the work holds"
    )]
    NoChecks,
    /// A check has no name or no command.
    #[error("run: every check has a name and a command")]
    EmptyCheck,
    /// Two checks have one name.
    #[error("run: two checks are named '{0}'")]
    SameName(String),
    /// The time is no duration.
    #[error("run: time '{0}' is no duration like '60m'")]
    Time(String),
    /// The base is no ref.
    #[error("run: base '{0}' is no ref a branch can start from")]
    Base(String),
    /// A pull request label is empty or contains control characters.
    #[error(
        "run.labels.pr must name a label without leading or trailing whitespace or control characters"
    )]
    Label,
    /// A label verifier has an invalid path or deadline.
    #[error(
        "a run label verifier needs an absolute program path and a timeout from above zero through 60s"
    )]
    LabelVerifier,
    /// A template is to be filled by an account that no pull request gets.
    #[error(
        "run.pull_request: template is filled by the account of the work, so it needs describe = true"
    )]
    Template,
    /// The template is none that yw knows.
    #[error("run.pull_request: template is true, false or \"own\", not '{0}'")]
    WhichTemplate(String),
    /// No branch can begin with the prefix.
    #[error("run: branch_prefix '{prefix}' cannot be used: {why}")]
    BranchPrefix {
        /// The prefix.
        prefix: String,
        /// The rule for one.
        why: BranchPrefixError,
    },
    /// The files to copy into a tree cannot be these.
    #[error("run.copy: {0}")]
    Copy(#[from] CopiedPathsError),
    /// The wait for the forge's checks is set in a way it cannot follow.
    #[error("run.ci: {0}")]
    Ci(&'static str),
    /// No run could start under the limits.
    #[error("run: {0}")]
    Limits(#[from] LimitsError),
    /// An option of a role's profile is invalid.
    #[error("{table}.{role}_profile: {error}")]
    Profile {
        /// The table that names the role.
        table: String,
        /// The role the profile belongs to.
        role: &'static str,
        /// Which option was invalid.
        error: ProfileError,
    },
    /// What agents are to be given beside their work cannot be this.
    #[error(transparent)]
    Tools(#[from] ToolsError),
    /// A profile leaves every agent as it is.
    #[error(
        "run.profiles.{0} names no agent; give it an implementer, a reviewer, or the options of one"
    )]
    EmptyProfile(ProfileName),
    /// There are more profiles than a person can be shown to choose from.
    #[error("run.profiles holds {} profiles at most", Profiles::MAX)]
    ManyProfiles,
    /// There are more views than a run takes pictures of.
    #[error("run.views: there are {} views at most", ViewCommand::MOST)]
    ManyViews,
    /// A view has a name that none may have.
    #[error("run.views: '{name}' is no name: {why}")]
    ViewName {
        /// What it is called.
        name: String,
        /// The rule for a name.
        why: ViewNameError,
    },
    /// Two views have one name.
    #[error("run.views: two views are named '{0}'")]
    SameView(ViewName),
    /// A view has nothing that shows it.
    #[error("run.views: the view '{0}' has no command")]
    EmptyView(ViewName),
    /// The time of a view is none.
    #[error("run.views: the timeout of the view '{0}' is a duration above zero like '5m'")]
    ViewTimeout(ViewName),
    /// One label leads to two pipelines.
    #[error(
        "run.pipelines: another row has a label that reads the same as '{0}'; neither case nor the \
         number of spaces tells labels apart"
    )]
    SameLabel(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    run: Option<Table>,
}

/// How a run works.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    /// The name of the program that does the work. When none is named, yw takes an installed one, but
    /// never one that has to be set up for runs first.
    implementer: Option<String>,
    /// The name of the program that reviews. When none is named, yw takes one as for the implementer,
    /// and another than the implementer's where it can.
    reviewer: Option<String>,
    /// The options of the agent that does the work.
    #[serde(default)]
    implementer_profile: ProfileTable,
    /// The options of the agent that reviews.
    #[serde(default)]
    reviewer_profile: ProfileTable,
    /// The tool servers that a profile can give its agent.
    #[serde(default)]
    tool_servers: Vec<ServerTable>,
    /// Other agents to choose for one run, 20 profiles at most. A name has 1 to 40 lowercase letters,
    /// digits, `-` and `_`, and begins with a letter or a digit.
    #[serde(default)]
    profiles: BTreeMap<ProfileName, RolesTable>,
    /// The pipeline of every run that no label leads elsewhere. `feature` when none is named.
    // Read apart, as only a run that starts needs it.
    pipeline: Option<toml::Value>,
    /// Which label leads to which pipeline. The first row whose label the item has counts.
    // Read apart too.
    pipelines: Option<toml::Value>,
    /// Where a run gets its worktree: `standalone` makes one for the run, unless the checkout has a
    /// pool, and `pool` takes one from the pool or starts no run. `standalone` when not set.
    #[serde(default)]
    worktree: WorktreeMode,
    /// How long the whole run may work, like `1h30m`. `60m` when not set.
    time: Option<String>,
    /// How many times the work may be sent back for a fix. 2 when not set.
    rounds: Option<u32>,
    /// What the agents may spend in dollars, where their program reports a cost. 10 when not set.
    budget_usd: Option<f64>,
    /// How many tokens both agents may use together, those read from a cache counted once. No limit when
    /// not set.
    tokens: Option<u64>,
    /// What the branch starts from and the pull request goes into. `origin/main` when not set.
    base: Option<String>,
    /// What the names of the branches begin with, 100 bytes at most and without a `/` at the end. Your
    /// handle when not set.
    branch_prefix: Option<String>,
    /// The commands that the agent that does the work may run beside those of the checks. It may add
    /// arguments to them.
    #[serde(default)]
    commands: Vec<String>,
    /// The names of the variables of your terminal that every command of a run gets beside the ones all
    /// runs pass on. The agents get them too, unless yw keeps their program apart from your own setup.
    #[serde(default)]
    variables: Vec<String>,
    /// The files and folders that git ignores and every tree of a run gets from the checkout, by their
    /// paths from its top. 50 at most.
    #[serde(default)]
    copy: Vec<String>,
    /// What makes a tree ready before an agent starts in it.
    #[serde(default)]
    prepare: Vec<CheckCommand>,
    /// What is run each time a run lets go of a tree, for what `prepare` started or made outside it.
    #[serde(default)]
    clean_up: Vec<CheckCommand>,
    /// What judges the work, in the order it is run. One at least.
    #[serde(default)]
    checks: Vec<CheckCommand>,
    /// What judges the work once more before the branch is pushed, run outside the tree.
    #[serde(default)]
    before_push: Vec<CheckCommand>,
    /// What takes a picture of how something looks, before the work and after it. 12 at most.
    #[serde(default)]
    views: Vec<ViewTable>,
    /// Whether each commit refers to the GitHub issues of the run's items, as `Refs #42`.
    #[serde(default)]
    refs: bool,
    /// The labels of the pull request, and of issues whose delivery or closing is proven.
    #[serde(default)]
    labels: RunLabels,
    /// Whether the pull request and its commits tell the title of the item and the agent's account of
    /// the work, to everybody who can read the repository, and whether every member of the project can
    /// read the story of the change.
    #[serde(default)]
    describe: bool,
    /// How the pull request opens.
    #[serde(default)]
    pull_request: PullRequestTable,
    /// How the run waits for the checks on its open pull request. Without this table it does not wait.
    ci: Option<CiTable>,
}

/// The options of one agent.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileTable {
    /// The model. The program's own choice when not set.
    model: Option<String>,
    /// How much the model reasons, in a word the program knows, like `high`. The program's own choice
    /// when not set.
    reasoning_effort: Option<String>,
    /// How long one turn of the agent may take, like `30m`, within the time left in the run. Only that
    /// time when not set.
    timeout: Option<String>,
    /// Variables for this agent alone, each with its value in quotes.
    // Read apart, as the library's own words of a value of the wrong type repeat it.
    environment: Option<toml::Value>,
    /// The names of the tool servers it can use. Only an agent that does the work has any.
    tool_servers: Option<Vec<String>>,
}

/// The table that a run with `profile` works by.
fn profile_table(profile: Option<&ProfileName>) -> String {
    profile.map_or_else(|| "run".to_owned(), |name| format!("run.profiles.{name}"))
}

/// The table of the agent at `place`.
fn agent_table(place: &AgentPlace) -> String {
    let table = profile_table(place.profile.as_ref());
    format!("{table}.{}_profile", place.role.as_str())
}

impl ProfileTable {
    /// The options of the agent at `place`, which can be given some of the tool `servers`, and what its
    /// variables hold.
    fn parse(
        self,
        place: &AgentPlace,
        servers: &[ToolServer],
    ) -> Result<(AgentProfile, AgentEnvironment), SettingsError> {
        let table = profile_table(place.profile.as_ref());
        let role = place.role.as_str();
        let agent = agent_table(place);
        let environment = AgentEnvironment::read(&agent, self.environment)?;
        let tool_servers = tools::given(&agent, place.role, self.tool_servers, servers)?;
        let invalid = |error| SettingsError::Profile {
            table: table.clone(),
            role,
            error,
        };
        let timeout = self
            .timeout
            .as_deref()
            .map(parse_duration)
            .transpose()
            .map_err(|_| invalid(ProfileError::Timeout))?;
        let profile = AgentProfile {
            model: self.model,
            reasoning_effort: self.reasoning_effort,
            timeout,
            environment: environment.names().cloned().collect(),
            tool_servers,
        };
        profile.validate().map_err(invalid)?;
        Ok((profile, environment))
    }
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

    /// The settings every run gets that names no profile, with the options of its two agents. Without
    /// limits of its own a run gets an hour, two fix rounds and ten dollars.
    fn of(
        table: Table,
        implementer_profile: AgentProfile,
        reviewer_profile: AgentProfile,
    ) -> Result<Self, SettingsError> {
        let time = match table.time {
            Some(text) => parse_duration(&text).map_err(|_| SettingsError::Time(text))?,
            None => Duration::HOUR,
        };
        let base = table.base.unwrap_or_else(|| "origin/main".to_owned());
        if base.is_empty() || base.starts_with('-') || base.chars().any(char::is_whitespace) {
            return Err(SettingsError::Base(base));
        }
        if table.checks.is_empty() {
            return Err(SettingsError::NoChecks);
        }
        for stage in [
            &table.prepare,
            &table.clean_up,
            &table.checks,
            &table.before_push,
        ] {
            check_names(stage)?;
        }
        if table.labels.pr.as_deref().is_some_and(|label| {
            label.is_empty() || label.trim() != label || label.chars().any(char::is_control)
        }) {
            return Err(SettingsError::Label);
        }
        for verifier in [
            &table.labels.delivered_verifier,
            &table.labels.closed_verifier,
        ]
        .into_iter()
        .flatten()
        {
            verifier.deadline()?;
        }
        let template = table.pull_request.template()?;
        if template != TemplateUse::None && !table.describe {
            return Err(SettingsError::Template);
        }
        let branch_prefix = table.branch_prefix.map(|prefix| {
            BranchPrefix::parse(&prefix).map_err(|why| SettingsError::BranchPrefix { prefix, why })
        });
        Ok(Self {
            implementer: table.implementer,
            reviewer: table.reviewer,
            implementer_profile,
            reviewer_profile,
            profile: None,
            chosen: None,
            worktree: table.worktree,
            limits: Limits::new(
                time,
                table.rounds.unwrap_or(2),
                Some(Money::from_dollars(table.budget_usd.unwrap_or(10.0))),
            )?
            .with_tokens(table.tokens)?,
            base,
            commands: table.commands,
            variables: table.variables,
            copy: CopiedPaths::parse(table.copy)?,
            prepare: table.prepare,
            clean_up: table.clean_up,
            checks: table.checks,
            before_push: table.before_push,
            views: views::parse(table.views)?,
            refs: table.refs,
            labels: table.labels,
            describe: table.describe,
            pull_request: PullRequestSettings {
                draft: table.pull_request.draft,
                template: template != TemplateUse::None,
            },
            own_template: None,
            branch_prefix: branch_prefix.transpose()?,
            ci: table.ci.map(CiTable::parse).transpose()?,
        })
    }
}

/// Whether the checks can be run and told apart.
fn check_names(checks: &[CheckCommand]) -> Result<(), SettingsError> {
    let mut names = BTreeSet::new();
    for check in checks {
        if check.name.trim().is_empty() || check.command.trim().is_empty() {
            return Err(SettingsError::EmptyCheck);
        }
        if !names.insert(&check.name) {
            return Err(SettingsError::SameName(check.name.clone()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[path = "ci_tests.rs"]
    mod ci_tests;
    #[path = "clean_up_tests.rs"]
    mod clean_up_tests;
    #[path = "copy_tests.rs"]
    mod copy_tests;
    #[path = "given_tests.rs"]
    mod given_tests;
    #[path = "pipeline_tests.rs"]
    mod pipeline_tests;
    #[path = "profile_tests.rs"]
    mod profile_tests;
    #[path = "stage_tests.rs"]
    mod stage_tests;
    #[path = "tool_tests.rs"]
    mod tool_tests;
    #[path = "view_tests.rs"]
    mod view_tests;

    /// How a run works by this file when it names no profile.
    fn parsed(text: &str) -> Result<RunSettings, SettingsError> {
        RunFile::parse(text).map(|file| file.settings)
    }

    const CHECK: &str = "[[run.checks]]\nname = \"tests\"\ncommand = \"cargo test\"\n";

    #[test]
    fn a_check_is_all_a_repository_must_name() {
        let settings = parsed(CHECK).unwrap();
        assert_eq!(
            settings.limits,
            Limits::new(Duration::HOUR, 2, Some(Money::from_dollars(10.0))).unwrap()
        );
        assert_eq!(settings.base, "origin/main");
        assert_eq!(settings.checks[0].command, "cargo test");
    }

    #[test]
    fn a_repository_sets_its_own_limits() {
        let settings = parsed(&format!(
            "[run]\ntime = \"90m\"\nrounds = 0\nbudget_usd = 2.5\nbase = \"main\"\n{CHECK}"
        ))
        .unwrap();
        assert_eq!(
            settings.limits,
            Limits::new(Duration::minutes(90), 0, Some(Money::from_dollars(2.5))).unwrap()
        );
        assert_eq!(settings.base, "main");
    }

    #[test]
    fn settings_no_run_could_follow_are_refused() {
        let refused = |text: &str| parsed(text).unwrap_err();
        assert_eq!(refused(""), SettingsError::NoChecks);
        assert_eq!(refused("[run]\nrounds = 1\n"), SettingsError::NoChecks);
        assert_eq!(
            refused(&format!("{CHECK}[run.pull_request]\ntemplate = true\n")),
            SettingsError::Template
        );
        assert_eq!(
            refused(&format!("{CHECK}[run.pull_request]\ntemplate = \"own\"\n")),
            SettingsError::Template
        );
        assert_eq!(
            refused(&format!("{CHECK}[run.pull_request]\ntemplate = \"mine\"\n")),
            SettingsError::WhichTemplate("mine".to_owned())
        );
        assert_eq!(
            refused(&format!("{CHECK}{CHECK}")),
            SettingsError::SameName("tests".to_owned())
        );
        assert_eq!(
            refused("[[run.checks]]\nname = \"tests\"\ncommand = \" \"\n"),
            SettingsError::EmptyCheck
        );
        let with = |line: &str| refused(&format!("[run]\n{line}\n{CHECK}"));
        assert_eq!(
            with("time = \"soon\""),
            SettingsError::Time("soon".to_owned())
        );
        assert_eq!(
            with("budget_usd = 0"),
            SettingsError::Limits(LimitsError::NoBudget)
        );
        assert_eq!(
            with("base = \"--force\""),
            SettingsError::Base("--force".to_owned())
        );
        assert!(matches!(
            with("branch_prefix = \"agents/\""),
            SettingsError::BranchPrefix { .. }
        ));
        assert!(matches!(with("budget = 3"), SettingsError::Form(_)));
    }
}
