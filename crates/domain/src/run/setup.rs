//! How the runs of a machine work, as far as the person whose machine it is reads and changes it from
//! the browser: who works, and what a pull request looks like. What is executed there, what a run may
//! take and where its work goes is never part of it. What the browser and the machine say of that is
//! sealed, and nobody between them reads it.

mod place;
mod sealed;
mod wanted;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use super::RunKey;
use super::agents::{AgentProgramName, AgentWord, ProfileName};
use super::pipeline::{MachinePipelines, PipelineName};
use super::starts::{SoughtPull, Starts};
use super::tree_files::{SoughtName, TreeFiles};
use crate::ids::SetupAskId;
use crate::item::SendingKey;
use crate::radar::BranchName;
use crate::session::CheckoutToken;
use crate::text::{is_sha256, is_slug, string_value, written};

pub use place::{AgentField, FieldRefused, RunRole, SetupPlace, SetupPlaceError};
pub use sealed::{SealedText, SealedTextError};
pub use wanted::{
    AgentDraft, ProfileDraft, PullRequestDraft, RoleDraft, SetupDraft, WantedAgent, WantedProfile,
    WantedPullRequest, WantedRole, WantedSetup,
};

/// What the run settings of a machine call an agent's program.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProgramId(String);

/// Why a text is no name of a program in run settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a program is named by 1 to 40 lowercase letters, digits, '-' and '_'")]
pub struct ProgramIdError;

impl ProgramId {
    /// The longest name, in characters.
    pub const MAX_CHARS: usize = 40;

    /// Parses a name.
    ///
    /// # Errors
    /// [`ProgramIdError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, ProgramIdError> {
        if is_slug(text, Self::MAX_CHARS, &['-', '_']) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ProgramIdError)
        }
    }
}

string_value!(ProgramId, ProgramIdError);

/// What the branches of runs begin with, in place of the handle of the member who runs them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BranchPrefix(String);

/// Why no branch can begin with a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "a prefix of branches is 1 to {} characters that a git branch can begin with, without a '/' at \
     its end",
    BranchPrefix::MAX_BYTES
)]
pub struct BranchPrefixError;

impl BranchPrefix {
    /// The longest prefix, in bytes: what follows it still fits in a branch's name.
    pub const MAX_BYTES: usize = 100;

    /// Parses a prefix.
    ///
    /// # Errors
    /// [`BranchPrefixError`] when no branch can begin with the text.
    pub fn parse(text: &str) -> Result<Self, BranchPrefixError> {
        let begins = BranchName::parse(text).is_ok() && text.len() <= Self::MAX_BYTES;
        begins
            .then(|| Self(text.to_owned()))
            .ok_or(BranchPrefixError)
    }

    /// The prefix, and each shorter one that ends before a `/`. Git keeps no branch of these names
    /// beside one that begins with the prefix.
    pub fn stems(&self) -> impl Iterator<Item = &str> {
        let ends = self.0.match_indices('/').map(|(at, _)| at);
        ends.chain([self.0.len()])
            .filter_map(|end| self.0.get(..end))
    }
}

string_value!(BranchPrefix, BranchPrefixError);

/// The text of a template that a person keeps on their machine for the pull requests of runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TemplateText(String);

/// Why a text is no template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "a template is 1 to {} bytes of text, with no control characters but line breaks and tabs",
    TemplateText::MAX_BYTES
)]
pub struct TemplateTextError;

impl TemplateText {
    /// The longest template, in bytes.
    pub const MAX_BYTES: usize = 16 * 1024;

    /// Parses a template, without the blank space at both ends and with every line ended in one way.
    ///
    /// # Errors
    /// [`TemplateTextError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, TemplateTextError> {
        let text = text.replace("\r\n", "\n");
        written(&text, Self::MAX_BYTES)
            .filter(|text| text.len() <= Self::MAX_BYTES)
            .map(|text| Self(text.to_owned()))
            .ok_or(TemplateTextError)
    }
}

string_value!(TemplateText, TemplateTextError);

/// Tells whether the setup of a machine is still the one that a person was shown: the SHA-256 of it,
/// in 64 lowercase hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SetupDigest(String);

/// Why a text is no digest of a setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a digest of a setup is 64 lowercase hexadecimal digits")]
pub struct SetupDigestError;

impl SetupDigest {
    /// Parses a digest.
    ///
    /// # Errors
    /// [`SetupDigestError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, SetupDigestError> {
        if is_sha256(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(SetupDigestError)
        }
    }
}

string_value!(SetupDigest, SetupDigestError);

/// The program of a role, as a machine's file names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetProgram {
    /// None: a profile leaves the role the program it has without the profile, and else the machine
    /// takes one that is installed.
    Any,
    /// This one.
    Named(ProgramId),
    /// Something that names no program yw runs there. It stays on the machine, as it can be a path.
    Unknown,
}

/// The agent of a role, as a machine's file sets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetAgent {
    /// The program it runs in.
    pub program: SetProgram,
    /// The model it is told to use; `None` for the program's own choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<AgentWord>,
    /// How much it is told to reason; `None` for the program's own choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<AgentWord>,
    /// Whether the file bounds the time of its commands, which is changed there alone.
    #[serde(default)]
    pub is_timed: bool,
    /// Whether the file gives it environment variables. Neither their names nor what they hold is told.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_variables: bool,
    /// Whether the file gives it tool servers.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_tool_servers: bool,
}

/// The agents of a profile; `None` for a role that it leaves as it is without the profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetProfile {
    /// The one that does the work.
    pub implementer: Option<SetAgent>,
    /// The one that reviews it.
    pub reviewer: Option<SetAgent>,
}

/// What the work of runs begins from and is published against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetBase {
    /// A branch of a remote.
    Remote {
        /// The remote, which is changed in the file alone: it says where the work goes.
        remote: BranchName,
        /// The branch.
        branch: BranchName,
    },
    /// A branch of the checkout itself.
    Local(BranchName),
    /// Something else that git finds a commit by. It is changed in the file alone.
    InFile,
}

/// Which template the text of a pull request fills.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateUse {
    /// None.
    #[default]
    None,
    /// The one the repository has for pull requests.
    Repository,
    /// The one the person keeps on the machine.
    Own,
}

/// The template that a person keeps on their machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnTemplate {
    /// There is none.
    Absent,
    /// This one.
    Text(TemplateText),
    /// A file is there that is not read: it is a link, or holds no template.
    InFile,
}

/// What the pull requests of runs look like.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetPullRequest {
    /// Whether the title of the item and the account of the work go into it.
    pub describe: bool,
    /// Whether it opens as a draft.
    pub draft: bool,
    /// The template its text fills.
    pub template: TemplateUse,
    /// The person's own template, whether it is used or not.
    pub own_template: OwnTemplate,
}

/// How runs work on a machine by its file, as far as it is shown in the browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSetup {
    /// The agent that does the work of a run that names no profile.
    pub implementer: SetAgent,
    /// The one that reviews it.
    pub reviewer: SetAgent,
    /// The profiles, by their names.
    pub profiles: BTreeMap<ProfileName, SetProfile>,
    /// The pipeline of an item that no label leads elsewhere; `None` when what the file says of
    /// pipelines cannot be used.
    pub pipeline: Option<PipelineName>,
    /// What the work begins from.
    pub base: SetBase,
    /// What branches begin with; `None` for the member's handle.
    pub branch_prefix: Option<BranchPrefix>,
    /// What a pull request looks like.
    pub pull_request: SetPullRequest,
}

/// A program that an agent can work in on a machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferedProgram {
    /// What the file calls it.
    pub id: ProgramId,
    /// Its name, as a person reads it.
    pub name: AgentProgramName,
    /// How much it can be told to reason, from the least; empty when it cannot be told.
    pub efforts: Vec<AgentWord>,
    /// The models that the machine knows for it, as [`Self::models_of`] keeps them. The program can
    /// work with others too.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "known_models"
    )]
    pub models: Vec<AgentWord>,
    /// Whether a run works in it only where it is named; else the machine can choose it as well.
    pub is_explicit: bool,
}

impl OfferedProgram {
    /// The most models that are told of a program.
    pub const MOST_MODELS: usize = 20;

    /// The first of these `names`, each once. A text that names no model is left out: the names are a help
    /// to whoever fills in a form, and nothing depends on them.
    pub fn models_of(names: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<AgentWord> {
        let mut models = Vec::new();
        for name in names {
            if models.len() == Self::MOST_MODELS {
                break;
            }
            if let Ok(model) = AgentWord::parse(name.as_ref())
                && !models.contains(&model)
            {
                models.push(model);
            }
        }
        models
    }
}

fn known_models<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<AgentWord>, D::Error> {
    Vec::<String>::deserialize(from).map(OfferedProgram::models_of)
}

/// A model that a program said it worked with in a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportedModel {
    /// The program.
    pub program: AgentProgramName,
    /// The model.
    pub model: AgentWord,
}

/// The setup of a machine as it stands, with what a person needs to change it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingSetup {
    /// The setup.
    pub setup: RunSetup,
    /// What tells whether it is still this one.
    pub digest: SetupDigest,
    /// The programs that can be chosen.
    pub programs: Vec<OfferedProgram>,
    /// The pipelines that can be chosen.
    pub pipelines: MachinePipelines,
    /// The runs whose pull request is open and got its description from the work. None of them goes on
    /// while pull requests get none.
    pub described: BTreeSet<RunKey>,
    /// The changes that the machine made last for whoever asked in the browser, by the key of each and the
    /// newest at the end.
    pub made: Vec<SendingKey>,
}

/// Why a machine does nothing of what it is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupClosed {
    /// It has no file of run settings.
    NoFile,
    /// The file cannot be used as it is. Only the machine's own terminal says why, as that quotes it.
    Unusable,
    /// It takes no commands from the browser.
    Commands,
}

/// Why a run at work would not go on with a changed setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkInTheWay {
    /// Its commits bear the title of the item, which pull requests are no longer to have.
    Described,
    /// A `yw` leads it that compares the agents of the file with those the run began with.
    LedByAnOlderYw,
}

/// Why a machine did not change its setup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupRefusal {
    /// It is no longer the one the person was shown. This is how it stands.
    Changed(Box<StandingSetup>),
    /// This field cannot be so.
    Field(FieldRefused),
    /// These runs would not go on.
    RunsAtWork {
        /// The runs.
        runs: BTreeSet<RunKey>,
        /// What stops them.
        why: WorkInTheWay,
    },
    /// A file of it is a link, which yw does not write through.
    Linked,
    /// The file could not be written. Only the machine's own terminal says why.
    NotWritten,
}

/// What is asked of a checkout that listens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "want", rename_all = "snake_case")]
pub enum SetupWant {
    /// To be told how its runs work.
    Read,
    /// To have them work so from now on.
    Change {
        /// The name the page gave to this change, by which the machine makes it once.
        key: SendingKey,
        /// The setup the person was shown.
        seen: SetupDigest,
        /// What they want of it.
        wanted: Box<WantedSetup>,
    },
    /// Something that only the machine can open.
    Sealed {
        /// What it is.
        sealed: SealedText,
    },
    /// To be told the names of its files.
    Files {
        /// What the names are to hold; `None` for all of them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sought: Option<SoughtName>,
    },
    /// To be told what a run can begin from there.
    Starts {
        /// What the pull requests are to be found by: a part of what is written of them, or the number
        /// or the address of one, which is then told alone, open or not. `None` for all that are open.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        search: Option<SoughtPull>,
    },
}

/// One thing a member asks of a checkout of theirs that listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupAsk {
    /// Its id, never given to another ask.
    pub id: SetupAskId,
    /// The checkout.
    pub checkout: CheckoutToken,
    /// What is asked.
    pub want: SetupWant,
}

/// What the checkout answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupAnswer {
    /// Its runs work so now: as they did, or as they were asked to.
    Stands(Box<StandingSetup>),
    /// There is nothing to show or change.
    Closed(SetupClosed),
    /// Nothing was changed, and why.
    Refused(SetupRefusal),
    /// What only the browser that asked can open.
    Sealed(SealedText),
    /// It takes commands from the browser, and does nothing for what was sealed now: that does not open
    /// with its code, was answered too long ago, or is a change that the page gave up.
    NotOpened,
    /// Files of the checkout.
    Files(TreeFiles),
    /// What a run can begin from.
    Starts(Box<Starts>),
}

impl SetupWant {
    /// Whether `answer` is one to this.
    pub const fn is_answered_by(&self, answer: &SetupAnswer) -> bool {
        match answer {
            SetupAnswer::Stands(_)
            | SetupAnswer::Closed(SetupClosed::NoFile | SetupClosed::Unusable) => match self {
                Self::Read | Self::Change { .. } => true,
                Self::Sealed { .. } | Self::Files { .. } | Self::Starts { .. } => false,
            },
            SetupAnswer::Refused(_) => match self {
                Self::Change { .. } => true,
                Self::Read | Self::Sealed { .. } | Self::Files { .. } | Self::Starts { .. } => {
                    false
                }
            },
            SetupAnswer::Closed(SetupClosed::Commands)
            | SetupAnswer::Sealed(_)
            | SetupAnswer::NotOpened => match self {
                Self::Sealed { .. } => true,
                Self::Read | Self::Change { .. } | Self::Files { .. } | Self::Starts { .. } => {
                    false
                }
            },
            SetupAnswer::Files(_) => match self {
                Self::Files { .. } => true,
                Self::Read | Self::Change { .. } | Self::Sealed { .. } | Self::Starts { .. } => {
                    false
                }
            },
            SetupAnswer::Starts(_) => match self {
                Self::Starts { .. } => true,
                Self::Read | Self::Change { .. } | Self::Sealed { .. } | Self::Files { .. } => {
                    false
                }
            },
        }
    }
}
