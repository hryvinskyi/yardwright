//! What a machine finds of the project in its checkout, beside what its runs execute there, and what a person
//! takes of it into the settings of the runs.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::commands::{CommandsFieldRefused, CommandsPart, RunsInTheWay};
use super::machine_want::MachineWant;
use crate::item::SendingKey;
use crate::text::{is_sha256, string_value};

/// What a component has inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentHolds {
    /// So many packages below its own.
    Packages(usize),
    /// So many documents.
    Documents(usize),
}

/// A part of the project that is built and judged by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectComponent {
    /// Its folder from the top of the project; empty for the top itself.
    pub root: String,
    /// What it is one of.
    pub kind: String,
    /// What it calls itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The file that tells of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// What it has inside.
    #[serde(flatten)]
    pub holds: ComponentHolds,
    /// Whether yw knows how such a component is judged.
    pub is_known: bool,
    /// The extension that told of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// A command line for a shell, from the top of the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectCommand {
    /// The line.
    pub text: String,
    /// The program that it starts, where the line plainly starts one of the machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// Whether that program is on the machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_here: Option<bool>,
}

/// The beginning of what a script of the project does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptBeginning {
    /// The beginning.
    pub text: String,
    /// How many characters are left out after it.
    pub more: usize,
}

/// Where the project says something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSource {
    /// The file, from the top of the project.
    pub file: String,
    /// The line in it, where it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

/// How a command is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalCertainty {
    /// The project names it.
    Named,
    /// Components of the kind usually have it.
    Usual,
    /// The project does not decide between several.
    Unclear,
}

/// How a proposal stands to the run settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalStands {
    /// Nothing was said of it yet.
    New,
    /// It was decided against.
    LeftOut,
    /// Its row runs it.
    There,
    /// Its row runs what the project said before.
    Changed,
    /// Its row runs what a person wrote.
    Yours,
}

/// A command that the project proposes, beside the row that it has or would have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedCommand {
    /// What a person names it by.
    pub id: String,
    /// The folder of the component that it is for; empty for the top.
    pub root: String,
    /// What that component is one of.
    pub kind: String,
    /// What it does, in a word of the project; empty for what makes a tree ready.
    pub name: String,
    /// All that are possible, one unless it is [`ProposalCertainty::Unclear`].
    pub commands: Vec<ProjectCommand>,
    /// What the scripts behind it do.
    pub runs: Vec<ScriptBeginning>,
    /// Where the project says so.
    pub said_by: Vec<ProjectSource>,
    /// How it is known.
    pub certainty: ProposalCertainty,
    /// Whether a workflow of the project runs it.
    pub in_workflow: bool,
    /// The part of its row.
    pub part: CommandsPart,
    /// The name of its row.
    pub row: String,
    /// How it stands to the run settings.
    pub stands: ProposalStands,
    /// What its row runs, once it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<String>,
    /// Whether it is taken when nothing is said about it.
    pub is_marked: bool,
    /// The extension that told of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// A row of the run settings that runs what the project does not name any more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowNotNamed {
    /// The part that it stands in.
    pub part: CommandsPart,
    /// Its name.
    pub row: String,
    /// What it runs.
    pub command: String,
}

/// A component whose files contradict each other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectQuestion {
    /// Its folder from the top of the project; empty for the top itself.
    pub root: String,
    /// What it is one of.
    pub kind: String,
    /// The files.
    pub files: Vec<String>,
}

/// Files that belong to no component, by the end of their names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UncoveredFiles {
    /// The end.
    pub extension: String,
    /// How many there are.
    pub files: usize,
}

/// A file that could say more and was not read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadFile {
    /// The file, from the top of the project.
    pub file: String,
    /// Why it was not read, for a person.
    pub why: String,
}

/// What a look at a project left aside.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftAside {
    /// The files that could say more.
    pub files: Vec<UnreadFile>,
    /// How many commands of each workflow yw does not know.
    pub commands: BTreeMap<String, usize>,
    /// How many commands are too long, or cannot be shown as they are written.
    pub unfit_commands: usize,
    /// How many packages lie in folders of others' code, samples and built files.
    pub packages: usize,
    /// How many more components there are than are named.
    pub components: usize,
    /// How many more proposals there are than are named.
    pub proposals: usize,
    /// How many files are too many, or have names that are no text.
    pub unnamed_files: usize,
    /// The folders of other repositories.
    pub repositories: Vec<String>,
}

/// What was found of a project, beside the run settings of its checkout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundProject {
    /// Its folder on the machine.
    pub folder: String,
    /// How many files the look went by.
    pub files: usize,
    /// Whether the checkout has run settings.
    pub has_settings: bool,
    /// What it consists of.
    pub components: Vec<ProjectComponent>,
    /// The commands that it proposes.
    pub proposals: Vec<ProposedCommand>,
    /// How many proposals would be marked if a part of the settings could hold more rows.
    pub without_room: usize,
    /// The rows that it does not name any more.
    pub not_named: Vec<RowNotNamed>,
    /// What it leaves open.
    pub questions: Vec<ProjectQuestion>,
    /// What belongs to no component.
    pub uncovered: Vec<UncoveredFiles>,
    /// What was not looked at.
    pub not_read: LeftAside,
}

/// Tells whether a project proposes for the settings what a person was shown, and whether the settings and
/// their earlier answers are still those: a SHA-256, in 64 lowercase hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProjectDigest(String);

/// Why a text is no digest of a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a digest of a project is 64 lowercase hexadecimal digits")]
pub struct ProjectDigestError;

impl ProjectDigest {
    /// Parses a digest.
    ///
    /// # Errors
    /// [`ProjectDigestError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, ProjectDigestError> {
        if is_sha256(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ProjectDigestError)
        }
    }
}

string_value!(ProjectDigest, ProjectDigestError);

/// What new settings say of the branch that work begins from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewBase {
    /// This one.
    Named(String),
    /// Nothing, for the reason `why`. Runs begin from the branch `begins` then, if its remote has it; without one
    /// none can begin.
    Unsaid {
        why: BaseUnsaid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        begins: Option<String>,
    },
}

/// Why no branch is known that work begins from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BaseUnsaid {
    /// The first branch of this remote has a name that cannot be shown as it is.
    NotShown(String),
    /// The clone does not say which branch of this remote is the first one.
    Unknown(String),
    /// Nothing says to which of these remotes work goes.
    AnyOf(Vec<String>),
    /// The repository has no remote.
    NoRemote,
}

impl NewBase {
    /// The branch that the settings get.
    pub fn named(&self) -> Option<&str> {
        match self {
            Self::Named(base) => Some(base),
            Self::Unsaid { .. } => None,
        }
    }

    /// Whether a run can begin before somebody writes a branch into the settings.
    pub const fn lets_runs_begin(&self) -> bool {
        match self {
            Self::Named(_) => true,
            Self::Unsaid { begins, .. } => begins.is_some(),
        }
    }
}

/// What was found of a project, with what a person needs to take something of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingProject {
    /// What was found.
    #[serde(flatten)]
    pub found: FoundProject,
    /// Of settings that would be new.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<NewBase>,
    /// How many entries are not told, beside components and proposals, as an answer holds no more.
    pub not_told: usize,
    /// What tells whether it still stands so.
    pub digest: ProjectDigest,
    /// The changes that the machine made last for whoever asked in the browser, by the key of each and the
    /// newest at the end.
    pub made: Vec<SendingKey>,
}

/// What a person says of a proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalChoice {
    /// They take it.
    Take,
    /// They decide against it.
    Leave,
    /// They take it with this command.
    Set(String),
}

/// A check that a person adds to those of the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnCheck {
    /// What they call it.
    pub name: String,
    /// The command.
    pub command: String,
}

/// What a person says of all that a project proposes, as they typed it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectDraft {
    /// By the ids of the proposals. One of which nothing is said is taken when it is marked.
    #[serde(default)]
    pub proposals: BTreeMap<String, ProposalChoice>,
    /// Their own checks.
    #[serde(default)]
    pub checks: Vec<OwnCheck>,
}

/// Why a machine that takes commands from the browser shows nothing of its project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectClosed {
    /// Its files were not known in time, or Git did not name them. Only the machine's own terminal says why.
    NoLook,
    /// Its run settings cannot be used as they are. Only the machine's own terminal says why.
    Unusable,
    /// What was answered there before cannot be read. Only the machine's own terminal says why.
    AnswersUnread,
    /// It is more than an answer holds.
    TooLong,
}

/// Why nothing can be made of what a person says of the proposals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChoiceFault {
    /// A run needs a check, and none is taken.
    NoCheck,
    /// The project proposes nothing by this id.
    Unknown(String),
    /// The project does not say which of several commands the proposal with this id is.
    Open(String),
    /// The proposal with this id is in the settings, and nothing is taken out of them here.
    IsThere(String),
    /// There is another check with this name.
    NameTaken(String),
    /// A part of the settings, or a row of it, cannot be so.
    Row {
        /// The name of the row; `None` when it is said of the part as a whole.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// Where it is and why it cannot be so. The place of a row is the one that it would have.
        #[serde(flatten)]
        refused: CommandsFieldRefused,
    },
}

/// Why a machine took nothing of its project into its settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectRefusal {
    /// The project, the settings or the earlier answers are no longer those that the person was shown. This
    /// is how they stand.
    Changed(Box<StandingProject>),
    /// This cannot be made of what they said.
    Choice(ChoiceFault),
    /// The settings are written in a way in which only the person at the machine changes them.
    ByHand {
        /// The rows, as they can be written into the file.
        rows: String,
    },
    /// The change stands in the way of these runs, and the person did not name them all.
    RunsAtWork(RunsInTheWay),
    /// A file is a link, which yw does not write through.
    Linked,
    /// The files could not be written. Only the machine's own terminal says why.
    NotWritten,
}

/// What is asked of a machine about its project.
pub type ProjectWant = MachineWant<ProjectDigest, ProjectDraft>;

/// What the machine answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectAnswer {
    /// The project proposes this, beside settings that are as they were or as they were asked to be.
    Stands(Box<StandingProject>),
    /// There is nothing to show or change.
    Closed(ProjectClosed),
    /// Nothing was changed, and why.
    Refused(ProjectRefusal),
}

#[cfg(test)]
#[path = "machine_project_tests.rs"]
mod tests;
