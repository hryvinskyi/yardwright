//! What a machine that listens for its member says and is told: the orders its member gave in the
//! browser, and how it takes and ends one.

use std::collections::BTreeSet;

use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use yw_domain::area::QualifiedArea;
use yw_domain::commit::{CommitSha, read_full};
use yw_domain::ids::{ItemId, RunAskId, RunOrderId, SetupAskId};
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_domain::run::agents::{MachineAgents, ProfileName};
use yw_domain::run::ask::RunWant;
use yw_domain::run::listener::{MachineLack, RestingRuns, RunMachine};
use yw_domain::run::order::ItemDigest;
use yw_domain::run::pipeline::{AnswerOnly, MachinePipelines, PipelineName};
use yw_domain::run::setup::SetupWant;
use yw_domain::run::start_point::{NewBranchName, OpensAs, StartsFrom, go_together};
use yw_domain::run::{RunKey, RunReason};
use yw_domain::session::CheckoutToken;

/// What a listening checkout says of itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListenRequest {
    /// The machine it is on.
    pub machine: RunMachine,
    /// The repository checked out.
    pub repository: RepoId,
    /// How many more runs may begin there now.
    pub room: u32,
    /// The runs that rest there.
    pub resting: RestingRuns,
    /// What the machine lacks to open a run's pull request.
    pub lacks: BTreeSet<MachineLack>,
    /// The agents its runs work with; `None` when they cannot be told.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agents: Option<MachineAgents>,
    /// The pipelines its runs can follow; `None` when they cannot be told.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pipelines: Option<MachinePipelines>,
    /// Those of them whose runs open no pull request.
    #[serde(skip_serializing_if = "AnswerOnly::is_empty")]
    pub answer_only: AnswerOnly,
    /// Whether it shows and changes how its runs work when its member asks.
    pub shows_setup: bool,
    /// Whether it takes commands from its member's browser.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub takes_commands: bool,
    /// Whether it names the files of its trees when its member asks.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub names_files: bool,
    /// Whether it begins a run from elsewhere than its base, opens its pull request as asked, changes a
    /// pull request that waits, and tells and deletes what a run left.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub begins_from: bool,
    /// Whether it ends when its member asks it to, and looks its machine over for them.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ends_and_checks: bool,
    /// Whether it tells of the candidates that its machine checks, and checks and publishes them, when its
    /// member asks.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keeps_candidates: bool,
}

/// What a listening checkout is told. An order or an ask this client cannot read is left out of it,
/// so that one of a kind a newer server gives keeps no other from being carried out.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RunOrdersGiven {
    /// What it was asked and has not taken, the one asked first first.
    #[serde(deserialize_with = "readable_orders")]
    pub waiting: Vec<GivenRunOrder>,
    /// What it took and has not said how it went.
    #[serde(deserialize_with = "readable_orders")]
    pub taken: Vec<GivenRunOrder>,
    /// The member's runs whose question has an answer they have not read.
    pub answered: BTreeSet<RunKey>,
    /// What the member asks of their runs here while they look at them, the one asked first first.
    #[serde(default, deserialize_with = "readable")]
    pub asks: Vec<GivenRunAsk>,
    /// What the member asks of how its runs work, the one asked first first.
    #[serde(default, deserialize_with = "readable")]
    pub setup_asks: Vec<GivenSetupAsk>,
}

/// Something asked of the machine of a run.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GivenRunAsk {
    /// Its id.
    pub id: RunAskId,
    /// The run.
    #[serde(deserialize_with = "made")]
    pub run: RunKey,
    /// What is asked.
    #[serde(flatten)]
    pub want: RunWant,
}

/// Something asked of the checkout about its setup.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GivenSetupAsk {
    /// Its id.
    pub id: SetupAskId,
    /// What is asked.
    #[serde(flatten)]
    pub want: SetupWant,
}

/// An order.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GivenRunOrder {
    /// Its id, never given to another order.
    pub id: RunOrderId,
    /// What is to be done.
    #[serde(flatten)]
    pub work: RunOrderWork,
}

/// What an order asks. The run it names always has the form of the keys yw makes.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunOrderWork {
    /// Begin a run of an item. The server gives one that begins from elsewhere than its base, whose
    /// branch was named or whose pull request is opened as asked under a kind of its own, which a client
    /// that knows nothing of that does not read.
    #[serde(alias = "start_from")]
    Start {
        /// The item.
        item: ItemId,
        /// The areas the run is to claim.
        areas: BTreeSet<QualifiedArea>,
        /// What the item said to the member who asked: the run works by no other text.
        seen: ItemDigest,
        /// The branch the run is to work from; `None` for the one the settings here name.
        #[serde(default)]
        base: Option<BranchName>,
        /// The profile whose agents are to do the work; `None` for those the settings here name for
        /// every run.
        #[serde(default)]
        profile: Option<ProfileName>,
        /// The pipeline the run is to follow; `None` for the one this machine decides on.
        #[serde(default)]
        pipeline: Option<PipelineName>,
        /// Where the run is to begin; `None` for its base.
        #[serde(default)]
        from: Option<StartsFrom>,
        /// What its branch is to be called; `None` for the name this machine makes.
        #[serde(default)]
        branch: Option<NewBranchName>,
        /// How it is to open its pull request; `None` for the way the settings here name.
        #[serde(default)]
        opens: Option<OpensAs>,
        /// The run that was begun; `None` until the order is taken.
        #[serde(default, deserialize_with = "made_unless_absent")]
        run: Option<RunKey>,
    },
    /// Stop a run.
    Stop {
        /// The run.
        #[serde(deserialize_with = "made")]
        run: RunKey,
    },
    /// Have a run that rests go on.
    Resume {
        /// The run.
        #[serde(deserialize_with = "made")]
        run: RunKey,
    },
    /// Bring what the base got into the branch of a run.
    BringInBase {
        /// The run.
        #[serde(deserialize_with = "made")]
        run: RunKey,
    },
    /// Check, review and show in a pull request the work that a run kept and did not show.
    Publish {
        /// The run.
        #[serde(deserialize_with = "made")]
        run: RunKey,
    },
    /// Give the pull request of a run another base.
    Retarget {
        /// The run.
        #[serde(deserialize_with = "made")]
        run: RunKey,
        /// The branch it is to go into.
        base: BranchName,
        /// Whether it goes there already, as somebody changed it on the forge.
        moved: bool,
    },
    /// Have a run go on from commits that others pushed to its pull request.
    GoOnFrom {
        /// The run.
        #[serde(deserialize_with = "made")]
        run: RunKey,
        /// The last of them, by its full name: the member agreed to go on from that one.
        #[serde(deserialize_with = "read_full")]
        head: CommitSha,
    },
}

impl RunOrderWork {
    /// Whether what it asks goes together.
    fn goes_together(&self) -> bool {
        match self {
            Self::Start {
                base,
                from,
                branch,
                opens,
                ..
            } => go_together(base.as_ref(), from.as_ref(), branch.as_ref(), *opens).is_ok(),
            Self::Stop { .. }
            | Self::Resume { .. }
            | Self::BringInBase { .. }
            | Self::Publish { .. }
            | Self::Retarget { .. }
            | Self::GoOnFrom { .. } => true,
        }
    }
}

/// Says that a checkout carries an order out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TakeRunOrder {
    /// The checkout.
    pub listener: CheckoutToken,
    /// The run it begins; `None` for an order about a run there is.
    pub run: Option<RunKey>,
}

/// Says how an order ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EndRunOrder {
    /// The checkout that carried it out.
    pub listener: CheckoutToken,
    /// Why it was not carried out; `None` when it was.
    pub refused: Option<RunReason>,
}

fn readable<'de, D: Deserializer<'de>, T: DeserializeOwned>(given: D) -> Result<Vec<T>, D::Error> {
    let asked = Vec::<Value>::deserialize(given)?;
    Ok(asked
        .into_iter()
        .filter_map(|one| {
            serde_json::from_value(one)
                .inspect_err(|error| tracing::debug!(%error, "what is asked cannot be read"))
                .ok()
        })
        .collect())
}

fn readable_orders<'de, D: Deserializer<'de>>(given: D) -> Result<Vec<GivenRunOrder>, D::Error> {
    let mut orders: Vec<GivenRunOrder> = readable(given)?;
    orders.retain(|order| order.work.goes_together());
    Ok(orders)
}

/// A key names a directory of the machine that reads it, so only one yw made is taken.
fn made<'de, D: Deserializer<'de>>(given: D) -> Result<RunKey, D::Error> {
    let run = RunKey::deserialize(given)?;
    if run.is_made() {
        Ok(run)
    } else {
        Err(D::Error::custom("the run is not named by a key yw made"))
    }
}

fn made_unless_absent<'de, D: Deserializer<'de>>(given: D) -> Result<Option<RunKey>, D::Error> {
    #[derive(Deserialize)]
    struct Made(#[serde(deserialize_with = "made")] RunKey);

    Ok(Option::<Made>::deserialize(given)?.map(|Made(run)| run))
}
