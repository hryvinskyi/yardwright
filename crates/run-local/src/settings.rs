//! How runs work in one repository: the `[run]` table of a file in the repository's git directory.
//!
//! The file names commands that run as the person. It lies where no branch can carry it, so those
//! commands are only ever the person's own.

mod choice;
mod profiles;
mod views;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::Duration;

use yw_domain::commit::CommitSha;
use yw_domain::item::EvidenceDigest;
use yw_domain::run::agents::{ProfileName, Profiles};
use yw_domain::run::view::{ViewName, ViewNameError};
use yw_domain::settings::parse_duration;
use yw_domain::tracker::IssueLabel;
use yw_run::{AgentProfile, Limits, LimitsError, Money, ProfileError, StepCommand};

pub use choice::{LabelledPipeline, PipelineChoice, Pipelines};
use profiles::RolesTable;
pub use profiles::RunFile;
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
    /// Trusted setup commands, run in the assigned tree before starting an agent.
    pub prepare: Vec<CheckCommand>,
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
    /// Whether the implementer's account of the work fills the template the repository has for pull
    /// requests.
    #[serde(default)]
    pub template: bool,
}

/// How a run waits for the forge's checks, and what it does once they accept the commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiSettings {
    /// How long one published commit is waited for.
    pub timeout: Duration,
    /// How often the forge is asked.
    pub every: Duration,
    /// The checks that must have accepted the commit, beside every other that started.
    pub required: Vec<String>,
    /// The checks whose refusal is a person's to settle, because its cause lies outside the work.
    #[serde(default)]
    pub person: Vec<String>,
    /// Whether the base is brought into the pull request when nothing but `person` refuses the
    /// commit and the base's newest commit shows that the cause is mended there.
    #[serde(default)]
    pub bring_in_base: bool,
    /// How many times refused and cancelled checks run again on a commit before a refusal goes to
    /// the agent, and a check that was cut off to the person.
    pub reruns: u32,
    /// What is said on the pull request, once for each accepted commit.
    pub comment: Option<CiComment>,
}

impl CiSettings {
    /// How long one wait can last: once the base was brought in, the commit made of the two is
    /// waited for as long as the published one.
    pub fn longest_wait(&self) -> Duration {
        self.timeout * if self.bring_in_base { 2 } else { 1 }
    }
}

/// A comment for an accepted commit, one line, naming the commit where it says `{commit}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CiComment(String);

impl CiComment {
    const COMMIT: &str = "{commit}";

    /// The comment as `head` gets it.
    pub fn on(&self, head: &CommitSha) -> String {
        self.0.replace(Self::COMMIT, head.as_str())
    }
}

impl TryFrom<String> for CiComment {
    type Error = SettingsError;

    fn try_from(text: String) -> Result<Self, SettingsError> {
        let named = text.contains(Self::COMMIT);
        let braces = text.replace(Self::COMMIT, "");
        if !named
            || text.trim() != text
            || text.chars().any(char::is_control)
            || braces.contains(['{', '}'])
        {
            return Err(SettingsError::Ci(
                "comment is one line that names the commit as {commit}",
            ));
        }
        Ok(Self(text))
    }
}

impl From<CiComment> for String {
    fn from(comment: CiComment) -> Self {
        comment.0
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

/// Labels a repository opts in to adding.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RunLabels {
    /// The name of an existing pull request label.
    pub pr: Option<String>,
    /// The existing issue label added on verified release inclusion.
    pub delivered: Option<IssueLabel>,
    /// The existing issue label added on verified factory closure.
    pub closed: Option<IssueLabel>,
    /// The trusted program that verifies release inclusion.
    pub delivered_verifier: Option<LabelVerifier>,
    /// The trusted program that verifies factory closure.
    pub closed_verifier: Option<LabelVerifier>,
}

/// A verifier whose absolute path and file digest are pinned in the run's policy.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LabelVerifier {
    /// The verifier executable outside the checkouts.
    pub program: PathBuf,
    /// The verifier file's SHA-256 digest.
    pub sha256: EvidenceDigest,
    /// The time allowed to verify one issue.
    pub timeout: String,
}

impl LabelVerifier {
    /// The verifier's positive deadline, capped at one minute.
    ///
    /// # Errors
    /// [`SettingsError::LabelVerifier`] if the path or deadline cannot be used.
    pub fn deadline(&self) -> Result<std::time::Duration, SettingsError> {
        parse_duration(&self.timeout)
            .ok()
            .filter(|time| {
                self.program.is_absolute() && *time > Duration::ZERO && *time <= Duration::MINUTE
            })
            .and_then(|time| std::time::Duration::try_from(time).ok())
            .ok_or(SettingsError::LabelVerifier)
    }
}

/// One check: a command that succeeds when the work holds.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckCommand {
    /// What a person calls it.
    pub name: String,
    /// The command, run by `sh` in the stage's working directory.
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
    #[error("run.pipelines: another row has the label '{0}'; case does not tell labels apart")]
    SameLabel(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    run: Option<Table>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    implementer: Option<String>,
    reviewer: Option<String>,
    #[serde(default)]
    implementer_profile: ProfileTable,
    #[serde(default)]
    reviewer_profile: ProfileTable,
    #[serde(default)]
    profiles: BTreeMap<ProfileName, RolesTable>,
    /// Read apart, as only a run that starts needs it.
    pipeline: Option<toml::Value>,
    /// Read apart too.
    pipelines: Option<toml::Value>,
    #[serde(default)]
    worktree: WorktreeMode,
    time: Option<String>,
    rounds: Option<u32>,
    budget_usd: Option<f64>,
    tokens: Option<u64>,
    base: Option<String>,
    #[serde(default)]
    commands: Vec<String>,
    #[serde(default)]
    variables: Vec<String>,
    #[serde(default)]
    prepare: Vec<CheckCommand>,
    #[serde(default)]
    checks: Vec<CheckCommand>,
    #[serde(default)]
    before_push: Vec<CheckCommand>,
    #[serde(default)]
    views: Vec<ViewTable>,
    #[serde(default)]
    refs: bool,
    #[serde(default)]
    labels: RunLabels,
    #[serde(default)]
    describe: bool,
    #[serde(default)]
    pull_request: PullRequestSettings,
    ci: Option<CiTable>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CiTable {
    timeout: Option<String>,
    every: Option<String>,
    #[serde(default)]
    required: Vec<String>,
    #[serde(default)]
    person: Vec<String>,
    #[serde(default)]
    bring_in_base: bool,
    #[serde(default)]
    reruns: u32,
    comment: Option<String>,
}

impl CiTable {
    fn parse(self) -> Result<CiSettings, SettingsError> {
        let positive = |text: Option<String>, otherwise, why| {
            text.map_or(Ok(otherwise), |text| {
                parse_duration(&text)
                    .ok()
                    .filter(|time| *time > Duration::ZERO)
                    .ok_or(SettingsError::Ci(why))
            })
        };
        let mut named = self.required.iter().chain(&self.person);
        if named.any(|name| name.trim().is_empty()) {
            return Err(SettingsError::Ci(
                "every check in required and person has a name",
            ));
        }
        if self.bring_in_base && self.person.is_empty() {
            return Err(SettingsError::Ci(
                "bring_in_base answers the refusals of the checks in person, and there is none",
            ));
        }
        Ok(CiSettings {
            timeout: positive(
                self.timeout,
                Duration::hours(2),
                "timeout is a duration like '90m'",
            )?,
            every: positive(
                self.every,
                Duration::seconds(30),
                "every is a duration like '30s'",
            )?,
            required: self.required,
            person: self.person,
            bring_in_base: self.bring_in_base,
            reruns: self.reruns,
            comment: self.comment.map(CiComment::try_from).transpose()?,
        })
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileTable {
    model: Option<String>,
    reasoning_effort: Option<String>,
    timeout: Option<String>,
}

impl ProfileTable {
    /// The options of `role`, which `table` names.
    fn parse(self, table: &str, role: &'static str) -> Result<AgentProfile, SettingsError> {
        let invalid = |error| SettingsError::Profile {
            table: table.to_owned(),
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
        };
        profile.validate().map_err(invalid)?;
        Ok(profile)
    }
}

impl RunSettings {
    /// Those of `issues` that a generated commit refers to: all, or none where the project does not
    /// want them in its commits.
    pub fn referred<'a>(&self, issues: &'a [u64]) -> &'a [u64] {
        if self.refs { issues } else { &[] }
    }

    /// The settings every run gets that names no profile. Without limits of its own a run gets an
    /// hour, two fix rounds and ten dollars.
    fn of(table: Table) -> Result<Self, SettingsError> {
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
        for stage in [&table.prepare, &table.checks, &table.before_push] {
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
        if table.pull_request.template && !table.describe {
            return Err(SettingsError::Template);
        }
        Ok(Self {
            implementer: table.implementer,
            reviewer: table.reviewer,
            implementer_profile: table.implementer_profile.parse("run", "implementer")?,
            reviewer_profile: table.reviewer_profile.parse("run", "reviewer")?,
            profile: None,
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
            prepare: table.prepare,
            checks: table.checks,
            before_push: table.before_push,
            views: views::parse(table.views)?,
            refs: table.refs,
            labels: table.labels,
            describe: table.describe,
            pull_request: table.pull_request,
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

    #[path = "pipeline_tests.rs"]
    mod pipeline_tests;
    #[path = "profile_tests.rs"]
    mod profile_tests;
    #[path = "stage_tests.rs"]
    mod stage_tests;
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
    fn a_comment_for_an_accepted_commit_names_that_commit() {
        let settings = |ci: &str| parsed(&format!("[run.ci]\n{ci}\n{CHECK}"));
        let ci = settings("comment = \"/deploy {commit}\"\ntimeout = \"20m\"")
            .unwrap()
            .ci
            .unwrap();
        assert_eq!(ci.timeout, Duration::minutes(20));
        let head = CommitSha::parse("0123456789abcdef0123456789abcdef01234567").unwrap();
        assert_eq!(
            ci.comment.unwrap().on(&head),
            "/deploy 0123456789abcdef0123456789abcdef01234567"
        );
        for refused in [
            "comment = \"/deploy\"",
            "comment = \"/deploy {commit}\\nnow\"",
            "comment = \"/deploy {commit} {branch}\"",
            "timeout = \"0m\"",
            "required = [\" \"]",
            "bring_in_base = true",
        ] {
            assert!(
                matches!(settings(refused), Err(SettingsError::Ci(_))),
                "{refused}"
            );
        }
    }

    #[test]
    fn a_wait_leaves_time_for_the_commit_made_with_the_base_too() {
        let once = "timeout = \"30m\"\nperson = [\"advisories\"]\n";
        for (options, minutes) in [
            (once.to_owned(), 30),
            (format!("{once}bring_in_base = true\n"), 60),
        ] {
            let settings = parsed(&format!("{CHECK}[run.ci]\n{options}")).unwrap();
            assert_eq!(
                settings.ci.unwrap().longest_wait(),
                Duration::minutes(minutes)
            );
        }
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
        assert!(matches!(with("budget = 3"), SettingsError::Form(_)));
    }
}
