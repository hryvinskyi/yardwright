//! What a machine says of the files that describe its pipelines, and what a person has become of one of them
//! from the browser: as the text of the file, or step by step.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use super::pipeline::{PipelineName, StepOutcome};
use crate::item::SendingKey;
use crate::text::{is_sha256, string_value};

/// Tells whether the text of a description is still the one a person was shown: its SHA-256, in 64 lowercase
/// hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DescriptionDigest(String);

/// Why a text is no digest of a description.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a digest of a description is 64 lowercase hexadecimal digits")]
pub struct DescriptionDigestError;

impl DescriptionDigest {
    /// Parses a digest.
    ///
    /// # Errors
    /// [`DescriptionDigestError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, DescriptionDigestError> {
        if is_sha256(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(DescriptionDigestError)
        }
    }
}

string_value!(DescriptionDigest, DescriptionDigestError);

/// A command of a step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescribedCommand {
    /// What it is called.
    pub name: String,
    /// What runs.
    pub command: String,
    /// The executor that it runs on; the machine itself when none is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
}

/// A step by the fields that the file has for it, as it is told and as a person types it. Only the machine
/// says whether a step can be so.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescribedStep {
    /// Which step of the text it is made of it was there, from 0, so that it can have another name; none where
    /// it is new, and where nobody says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<usize>,
    /// What it is called.
    pub name: String,
    /// What happens in it.
    pub does: String,
    /// What the agent is told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    /// What its person is asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    /// What it can come to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outcomes: Vec<String>,
    /// The commands of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub run: Vec<DescribedCommand>,
    /// How they have to end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<String>,
    /// What earlier steps have to come to for a run to take it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub when: BTreeMap<String, Vec<String>>,
    /// The files that it is for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub when_changed: Vec<String>,
    /// How many times it may refuse the work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempts: Option<u32>,
    /// Whether it is done at the same time as the step before it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub beside: bool,
}

/// What a person wants a description to say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum DescriptionDraft {
    /// This text.
    Text(String),
    /// These steps.
    Steps {
        /// The text whose other lines stay as they are, comments too; empty for a new description.
        of: String,
        /// What the pipeline is for.
        title: String,
        /// The steps, in order.
        steps: Vec<DescribedStep>,
    },
}

/// What is supposed of a run, to see which way it would go.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupposedOfRun {
    /// What steps come to.
    #[serde(default)]
    pub outcomes: BTreeMap<PipelineName, StepOutcome>,
    /// The files that the work changes; none while nothing is supposed of them.
    #[serde(default)]
    pub changed: Option<Vec<String>>,
}

/// What is asked of a machine about the descriptions of its pipelines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "want", rename_all = "snake_case", deny_unknown_fields)]
pub enum PipelinesWant {
    /// To be told which there are, or one of them.
    Read {
        /// The name of the one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<PipelineName>,
        /// An earlier version of that one in place of the file.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<u32>,
        /// The key of a change that the page waits for no more.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gives_up: Option<SendingKey>,
    },
    /// To be told what a draft would be, without writing it.
    Look {
        /// The name that the pipeline has or would have.
        name: PipelineName,
        /// What its description would say.
        draft: DescriptionDraft,
        /// What is supposed of a run that follows it.
        #[serde(default)]
        supposed: SupposedOfRun,
    },
    /// To have a description say something from now on.
    Change {
        /// The name the page gave to this change, by which the machine makes it once.
        key: SendingKey,
        /// The name of the pipeline.
        name: PipelineName,
        /// The text the person was shown; none when there was no file.
        #[serde(default)]
        seen: Option<DescriptionDigest>,
        /// What it is to say.
        wanted: DescriptionDraft,
    },
}

impl PipelinesWant {
    /// The key of the change that is to be made.
    pub const fn change(&self) -> Option<&SendingKey> {
        match self {
            Self::Read { .. } | Self::Look { .. } => None,
            Self::Change { key, .. } => Some(key),
        }
    }

    /// The key of the change that a page waits for no more.
    pub const fn gives_up(&self) -> Option<&SendingKey> {
        match self {
            Self::Read { gives_up, .. } => gives_up.as_ref(),
            Self::Look { .. } | Self::Change { .. } => None,
        }
    }
}

/// One pipeline in the list of a machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedPipeline {
    /// Its name.
    pub name: PipelineName,
    /// What it is for; none when no run can follow it.
    pub title: Option<String>,
    /// Why no run can follow it, for a person.
    pub unfit: Option<String>,
    /// Whether it has a file here. One without is yw's own.
    pub has_file: bool,
    /// Whether a file here can describe it. None describes the usual one.
    pub can_change: bool,
}

/// The pipelines of a machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedPipelines {
    /// Those a run can choose from, and those that are described in a way no run can follow.
    pub pipelines: Vec<ListedPipeline>,
    /// The changes that the machine made last for whoever asked in the browser, by the key of each and the
    /// newest at the end.
    pub made: Vec<SendingKey>,
}

/// A way that a run can take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PipelineWay {
    /// What leads along it.
    pub outcomes: BTreeMap<PipelineName, StepOutcome>,
    /// The steps on it, in order.
    pub steps: Vec<PipelineName>,
    /// What the run has come to at its end.
    pub ends: WayEnd,
}

/// What a run has come to at the end of its way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WayEnd {
    /// A pull request.
    PullRequest,
    /// The answer of its agent.
    Answer,
}

/// Whether a run takes a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepPassage {
    /// It does.
    Taken,
    /// It does not.
    LeftOut,
    /// Nobody can tell before more is supposed.
    NotKnown,
}

/// What decides whether a run takes a step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PassageBecause {
    /// What this step comes to.
    Step(PipelineName),
    /// Which files the work changes.
    Files,
}

/// A step on the way of a run that something is supposed of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriedStep {
    /// The step.
    pub name: PipelineName,
    /// Whether the run takes it.
    pub passage: StepPassage,
    /// Why not, or why nobody can tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub because: Option<PassageBecause>,
}

/// The way of a run that something is supposed of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriedWay {
    /// Every step of the pipeline.
    pub steps: Vec<TriedStep>,
    /// What the run has come to at its end; none while nobody can tell.
    pub ends: Option<WayEnd>,
}

/// What a description means.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PipelinePlan {
    /// What it is for.
    pub title: String,
    /// Its steps.
    pub steps: Vec<DescribedStep>,
    /// Every way through them.
    pub ways: Vec<PipelineWay>,
}

/// What a machine makes of the text of a description.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadDescription {
    /// A run can follow it.
    Fits(Box<PipelinePlan>),
    /// None can, for this reason, which is for a person.
    Unfit(String),
}

/// An earlier text of a description.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DescriptionVersion {
    /// Its number, from 1.
    pub number: u32,
    /// Since when it was the last one.
    #[serde(with = "time::serde::rfc3339")]
    pub since: OffsetDateTime,
}

/// A description as it stands or stood.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownPipeline {
    /// The name of the pipeline.
    pub name: PipelineName,
    /// The text; of yw's own pipelines one that describes the same, and empty where there is no such pipeline.
    pub text: String,
    /// What it means.
    pub reads: ReadDescription,
    /// What tells whether the file is still the same; none when there is no file.
    pub digest: Option<DescriptionDigest>,
    /// Whether a file here can describe it, as in [`ListedPipeline`].
    pub can_change: bool,
    /// The version that is shown; none for the file as it is.
    pub version: Option<u32>,
    /// The earlier texts, the oldest first.
    pub versions: Vec<DescriptionVersion>,
    /// The changes that the machine made last, as in [`ListedPipelines`].
    pub made: Vec<SendingKey>,
}

/// What became of a line of a description.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineFate {
    /// It stays.
    Kept,
    /// It goes.
    Removed,
    /// It is new.
    Added,
}

/// A line beside one that changed, or the changed line itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComparedLine {
    /// What became of it.
    pub fate: LineFate,
    /// The line.
    pub text: String,
}

/// A place where the file and a draft differ.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedPlace {
    /// The number of its first line in the file, from 1.
    pub from_line: usize,
    /// The number of its first line in the draft, from 1.
    pub to_line: usize,
    /// The lines.
    pub lines: Vec<ComparedLine>,
}

/// What a draft would be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookedAtDraft {
    /// The text that would be written.
    pub text: String,
    /// What it means.
    pub reads: ReadDescription,
    /// The way of a run of which is supposed as much of what the page said as fits the draft; none when no
    /// run can follow it.
    pub tried: Option<TriedWay>,
    /// How it differs from the file as it is.
    pub changes: Vec<ChangedPlace>,
}

/// Why a machine that takes commands from the browser tells nothing of its pipelines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelinesClosed {
    /// The checkout is no repository, or its descriptions cannot be read.
    Unusable,
    /// There is no such version of it.
    NotThere,
    /// It is more than an answer holds.
    TooLong,
}

/// Why a machine did not write a description.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DescriptionRefusal {
    /// It is no longer what the person was shown. This is how it stands.
    Changed(Box<ShownPipeline>),
    /// No run could follow it, for this reason, which is for a person.
    Unfit(String),
    /// The file, or the directory it lies in, is a link, which yw does not write through.
    Linked,
    /// The file could not be written. Only the machine's own terminal says why.
    NotWritten,
}

/// What the machine answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelinesAnswer {
    /// It has these.
    Listed(ListedPipelines),
    /// This one stands so: as it was, or as it was asked to be.
    Stands(Box<ShownPipeline>),
    /// The draft would be this.
    Looked(Box<LookedAtDraft>),
    /// There is nothing to show.
    Closed(PipelinesClosed),
    /// Nothing was written, and why.
    Refused(DescriptionRefusal),
}
