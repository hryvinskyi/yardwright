//! How runs work in one repository: the `[run]` table of a file in the repository's git directory.
//!
//! The file names commands that run as the person. It lies where no branch can carry it, so those
//! commands are only ever the person's own.

mod checks;
mod choice;
mod ci;
mod environment;
mod executors;
mod kept;
mod labels;
mod profiles;
mod text;
mod tools;
mod views;

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use thiserror::Error;
use time::Duration;

use yw_domain::run::agents::{ProfileName, Profiles};
use yw_domain::run::copied::{CopiedPaths, CopiedPathsError};
use yw_domain::run::setup::{BranchPrefix, BranchPrefixError, TemplateUse};
use yw_domain::run::tools::{AgentPlace, ToolServer};
use yw_domain::run::view::{ViewName, ViewNameError};
use yw_domain::settings::parse_duration;
use yw_run::{AgentProfile, Limits, LimitsError, Money, ProfileError};

use checks::CheckTable;
pub use checks::{ExtensionCheck, ExtensionSource, ProjectCheck};
pub use choice::{LabelledPipeline, PipelineChoice, Pipelines};
use ci::CiTable;
pub use ci::{CiComment, CiSettings};
pub use environment::AgentEnvironment;
pub use executors::{ExecutorName, ExecutorSettings};
pub use kept::{CheckCommand, PullRequestSettings, RunSettings, WorktreeMode};
pub use labels::{LabelVerifier, RunLabels};
pub(crate) use profiles::Roles;
use profiles::RolesTable;
pub use profiles::RunFile;
pub(crate) use text::FileText;
use tools::ServerTable;
pub use tools::ToolsError;
pub use views::ViewCommand;
use views::ViewTable;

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
    /// A check is to be made in two ways, or in none.
    #[error("run.checks: the check '{0}' has either a command or an extension, and not both")]
    HowJudged(String),
    /// A command has settings.
    #[error("run.checks: the check '{0}' has settings, which go with an extension")]
    SettingsOfCommand(String),
    /// A check names a program by what is no identifier of one.
    #[error("run.checks: the extension of the check '{check}' has no such identifier: {why}")]
    ExtensionId {
        /// The check.
        check: String,
        /// The rule for one.
        why: String,
    },
    /// An extension that judges the work is to do that elsewhere than on this machine.
    #[error("run.checks: the check '{0}' has 'on', which goes with a command")]
    ExtensionOnExecutor(String),
    /// An executor has a name that none may have.
    #[error(
        "run.executors: '{0}' is no name: it has 1 to 40 lowercase letters, digits and '-', and begins \
         with a letter or a digit"
    )]
    ExecutorName(String),
    /// Two executors have one name.
    #[error("run.executors: two executors are named '{0}'")]
    SameExecutor(ExecutorName),
    /// An executor needs a tool of no version.
    #[error("run.executors: '{executor}' needs the tool '{tool}' and does not say which version")]
    NoVersion {
        /// The executor.
        executor: ExecutorName,
        /// The tool.
        tool: String,
    },
    /// A command is to run where the settings know no place.
    #[error(
        "run.{stage}: '{command}' runs on '{executor}', and run.executors has none of that name"
    )]
    UnknownExecutor {
        /// The table of the command.
        stage: &'static str,
        /// The command, by its name.
        command: String,
        /// What it names.
        executor: ExecutorName,
    },
    /// What looks for evidence outside the tree is to run elsewhere than on this machine.
    #[error(
        "run.before_push: '{0}' has 'on', and a command of this stage runs on this machine only"
    )]
    BeforePushOnExecutor(String),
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
    checks: Vec<CheckTable>,
    /// The programs that are plugged in. A check names one by its `extension`.
    #[serde(default)]
    extensions: Vec<ExtensionSource>,
    /// Other places than this machine for commands. A command of `prepare`, `checks` or `clean_up` names
    /// one in `on`.
    #[serde(default)]
    executors: Vec<ExecutorSettings>,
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
    /// The base where the settings name none.
    pub const BASE: &'static str = "origin/main";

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
        let base = table.base.unwrap_or_else(|| Self::BASE.to_owned());
        if base.is_empty() || base.starts_with('-') || base.chars().any(char::is_whitespace) {
            return Err(SettingsError::Base(base));
        }
        if table.checks.is_empty() {
            return Err(SettingsError::NoChecks);
        }
        let checks = table.checks.into_iter().map(ProjectCheck::try_from);
        let checks: Vec<ProjectCheck> = checks.collect::<Result<_, _>>()?;
        for stage in [&table.prepare, &table.clean_up, &table.before_push] {
            check_names(stage.iter().map(|one| (one.name.as_str(), Some(one))))?;
        }
        check_names(checks.iter().map(|one| (one.name(), one.command())))?;
        if let Some(command) = table.before_push.iter().find(|one| one.on.is_some()) {
            return Err(SettingsError::BeforePushOnExecutor(command.name.clone()));
        }
        let of_checks = checks.iter().filter_map(ProjectCheck::command);
        let commands = (table.prepare.iter().map(|one| ("prepare", one)))
            .chain(of_checks.map(|one| ("checks", one)))
            .chain(table.clean_up.iter().map(|one| ("clean_up", one)))
            .filter_map(|(stage, one)| Some((stage, one.name.as_str(), one.on.as_ref()?)));
        executors::check(&table.executors, commands)?;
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
            checks,
            extensions: table.extensions,
            executors: table.executors,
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
fn check_names<'c>(
    checks: impl Iterator<Item = (&'c str, Option<&'c CheckCommand>)>,
) -> Result<(), SettingsError> {
    let mut names = BTreeSet::new();
    for (name, command) in checks {
        let is_blank = |check: &CheckCommand| check.command.trim().is_empty();
        if name.trim().is_empty() || command.is_some_and(is_blank) {
            return Err(SettingsError::EmptyCheck);
        }
        if !names.insert(name) {
            return Err(SettingsError::SameName(name.to_owned()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[path = "check_tests.rs"]
    mod check_tests;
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
        let command = settings.checks[0].command().unwrap();
        assert_eq!(command.command, "cargo test");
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
