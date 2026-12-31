//! A checkout whose machine listens for what its member asks from the browser.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::{Duration, OffsetDateTime};

use super::RunKey;
use super::agents::{MachineAgents, ProfileName};
use super::order::Wanted;
use super::pipeline::{AnswerOnly, MachinePipelines, PipelineChoice, PipelineName};
use crate::ids::MemberId;
use crate::program::ProgramVersion;
use crate::repo::RepoId;
use crate::report::MachineId;
use crate::session::{CheckoutToken, HostName};

/// The machine a run works on or a checkout is on, for its own member alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunMachine {
    /// Its id, which tells it from another machine of the same name.
    pub id: MachineId,
    /// Its name, for a person to read.
    pub host: HostName,
}

/// The runs that rest on a machine: no process there drives them, and an order can have one go on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "BTreeSet<RunKey>", into = "BTreeSet<RunKey>")]
pub struct RestingRuns(BTreeSet<RunKey>);

/// Why a list is not the runs that rest on a machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RestingRunsError {
    /// There are more than a listener may name.
    #[error("a listener names 50 resting runs at most")]
    TooMany,
    /// A key does not have the form of those yw makes.
    #[error("a resting run is named by a key yw made")]
    NotMade,
}

impl RestingRuns {
    /// The most runs a listener names.
    pub const MAX: usize = 50;

    /// The runs of these keys.
    ///
    /// # Errors
    /// [`RestingRunsError`] for more than [`Self::MAX`] keys, and for one yw does not make.
    pub fn new(runs: BTreeSet<RunKey>) -> Result<Self, RestingRunsError> {
        if runs.len() > Self::MAX {
            return Err(RestingRunsError::TooMany);
        }
        if !runs.iter().all(RunKey::is_made) {
            return Err(RestingRunsError::NotMade);
        }
        Ok(Self(runs))
    }

    /// Every key.
    pub fn all(&self) -> &BTreeSet<RunKey> {
        &self.0
    }
}

impl TryFrom<BTreeSet<RunKey>> for RestingRuns {
    type Error = RestingRunsError;

    fn try_from(runs: BTreeSet<RunKey>) -> Result<Self, Self::Error> {
        Self::new(runs)
    }
}

impl From<RestingRuns> for BTreeSet<RunKey> {
    fn from(runs: RestingRuns) -> Self {
        runs.0
    }
}

/// What a machine lacks to open the pull request of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineLack {
    /// The program that talks to the forge is not installed.
    ForgeTool,
    /// That program is not signed in.
    ForgeSignIn,
}

/// Why a text names nothing a machine can lack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a machine lacks forge_tool or forge_sign_in")]
pub struct MachineLackError;

impl MachineLack {
    /// Parses its name.
    ///
    /// # Errors
    /// [`MachineLackError`] for any other text.
    pub fn parse(text: &str) -> Result<Self, MachineLackError> {
        match text {
            "forge_tool" => Ok(Self::ForgeTool),
            "forge_sign_in" => Ok(Self::ForgeSignIn),
            _ => Err(MachineLackError),
        }
    }
}

/// What a listening checkout last said of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunListener {
    /// The member whose machine it is: the only one who sees it and asks anything of it.
    pub member: MemberId,
    /// The checkout, which tells it from the member's other listeners.
    pub checkout: CheckoutToken,
    /// The machine the checkout is on.
    pub machine: RunMachine,
    /// The repository checked out.
    pub repository: RepoId,
    /// How many more runs may begin there now.
    pub room: u32,
    /// The runs that rest there.
    pub resting: RestingRuns,
    /// What the machine lacks to open a run's pull request.
    pub lacks: BTreeSet<MachineLack>,
    /// The agents its runs work with; `None` when it does not say.
    pub agents: Option<MachineAgents>,
    /// The pipelines its runs can follow; `None` when it does not say.
    pub pipelines: Option<MachinePipelines>,
    /// Those of them whose runs open no pull request, so that what it [`lacks`](Self::lacks) keeps none from
    /// starting. An older `yw` names none.
    pub answer_only: AnswerOnly,
    /// Whether it shows and changes how its runs work when its member asks. An older `yw` does not.
    pub shows_setup: bool,
    /// Whether it takes commands from its member's browser. An older `yw` does not.
    pub takes_commands: bool,
    /// Whether it names the files of its trees when its member asks. An older `yw` does not.
    pub names_files: bool,
    /// Whether it begins a run from elsewhere than its base, opens its pull request as asked, changes a
    /// pull request that waits, and tells and deletes what a run left. An older `yw` does not.
    pub begins_from: bool,
    /// Whether it ends when its member asks it to, and looks its machine over for them. An older `yw` does
    /// neither.
    pub ends_and_checks: bool,
    /// Whether it tells of the candidates that its machine checks, and checks and publishes them, when its
    /// member asks. An older `yw` does not.
    pub keeps_candidates: bool,
    /// The version of its `yw`; `None` when it named none.
    pub version: Option<ProgramVersion>,
    /// When it was last heard.
    pub seen_at: OffsetDateTime,
}

impl RunListener {
    /// How long a listener that says nothing still counts as listening.
    pub const SILENT: Duration = Duration::seconds(45);

    /// How old the last word written down may grow while a listener repeats itself: well under
    /// [`Self::SILENT`], so that one that goes on repeating itself never seems to have left.
    pub const TOLD_EVERY: Duration = Duration::seconds(15);

    /// Whether it listens at `now`.
    pub fn is_listening(&self, now: OffsetDateTime) -> bool {
        now - self.seen_at <= Self::SILENT
    }

    /// Whether its `yw` knows how to carry out an order for `wanted`.
    pub const fn can_do(&self, wanted: &Wanted) -> bool {
        self.begins_from || !wanted.needs_begins_from()
    }

    /// Whether its machine names this profile, so that a run can be started there with its agents.
    pub fn names(&self, profile: &ProfileName) -> bool {
        let agents = self.agents.as_ref();
        agents.is_some_and(|agents| agents.profiles.all().contains_key(profile))
    }

    /// Whether a run can be started there that follows this pipeline: its machine names it, and its
    /// description fits.
    pub fn offers(&self, pipeline: &PipelineName) -> bool {
        let pipelines = self.pipelines.as_ref();
        pipelines.is_some_and(|pipelines| {
            matches!(pipelines.all().get(pipeline), Some(PipelineChoice::Fit(_)))
        })
    }

    /// Whether this word is worth writing down over `kept`, the one written of the same checkout:
    /// it says something else, or that one has grown old.
    pub fn is_news(&self, kept: Option<&Self>) -> bool {
        kept.is_none_or(|kept| {
            self.machine != kept.machine
                || self.repository != kept.repository
                || self.room != kept.room
                || self.resting != kept.resting
                || self.lacks != kept.lacks
                || self.agents != kept.agents
                || self.pipelines != kept.pipelines
                || self.answer_only != kept.answer_only
                || self.shows_setup != kept.shows_setup
                || self.takes_commands != kept.takes_commands
                || self.names_files != kept.names_files
                || self.begins_from != kept.begins_from
                || self.ends_and_checks != kept.ends_and_checks
                || self.keeps_candidates != kept.keeps_candidates
                || self.version != kept.version
                || self.seen_at - kept.seen_at > Self::TOLD_EVERY
        })
    }
}
