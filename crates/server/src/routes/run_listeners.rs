//! `PUT` and `DELETE /v1/run-listeners/{checkout}`: a checkout says that its machine listens for what
//! its member asks from the browser, and hears what was asked; and that it listens no more.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use yw_app::use_cases::{ListenInput, ListenerOrders};
use yw_domain::area::QualifiedArea;
use yw_domain::ids::{ItemId, RunAskId, RunOrderId, SetupAskId};
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_domain::run::RunKey;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::ask::{RunAsk, RunWant};
use yw_domain::run::listener::{MachineLack, RestingRuns};
use yw_domain::run::order::{ItemDigest, OrderState, RunOrder, Wanted};
use yw_domain::run::pipeline::PipelineName;
use yw_domain::run::setup::{SetupAsk, SetupWant};
use yw_domain::session::CheckoutToken;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{
    MachineBody, checkout_in_path, made_run, parse, parse_required, required, shaped,
};
use crate::http::AppState;
use crate::views::{Done, reply};

/// What a machine says of the agents of its runs.
const AGENTS: &str = "it has 'usual' and may have 'profiles', at most 20 by name; each is 'ready' with an 'implementer' and a 'reviewer', of a 'program' and perhaps a 'model' and an 'effort', or 'unready' with one line of 1 to 500 characters that says why";

/// What a machine says of the pipelines of its runs.
const PIPELINES: &str = "it has at most 20 pipelines by name; each is 'fit' with its title, one line of 1 to 80 characters, or 'unfit' and nothing more";

/// The body of `PUT /v1/run-listeners/{checkout}`.
#[derive(Deserialize)]
pub struct ListenBody {
    machine: Option<MachineBody>,
    repository: Option<String>,
    room: Option<u32>,
    resting: Option<Vec<String>>,
    lacks: Option<Vec<String>>,
    agents: Option<Value>,
    pipelines: Option<Value>,
    #[serde(default)]
    shows_setup: bool,
    #[serde(default)]
    takes_commands: bool,
    #[serde(default)]
    names_files: bool,
}

impl ListenBody {
    fn input(self, checkout: CheckoutToken) -> Result<ListenInput, ApiError> {
        let resting = required("resting", self.resting)?
            .iter()
            .map(|run| parse("resting", run, made_run))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let lacks = self
            .lacks
            .unwrap_or_default()
            .iter()
            .map(|lack| parse("lacks", lack, MachineLack::parse))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let agents = self
            .agents
            .map(|agents| shaped("agents", agents, AGENTS))
            .transpose()?;
        let pipelines = self
            .pipelines
            .map(|pipelines| shaped("pipelines", pipelines, PIPELINES))
            .transpose()?;
        Ok(ListenInput {
            checkout,
            machine: required("machine", self.machine)?.machine()?,
            repository: parse_required("repository", self.repository.as_deref(), RepoId::parse)?,
            room: required("room", self.room)?,
            resting: RestingRuns::new(resting)
                .map_err(|error| ApiError::invalid_field("resting", &error))?,
            lacks,
            agents,
            pipelines,
            shows_setup: self.shows_setup,
            takes_commands: self.takes_commands,
            names_files: self.names_files,
        })
    }
}

/// What a machine is told that listens.
#[derive(Serialize)]
struct ListenerAnswer {
    /// What it was asked and has not taken, the one asked first first.
    waiting: Vec<GivenOrder>,
    /// What it took and has not said how it went.
    taken: Vec<GivenOrder>,
    /// The member's runs whose question has an answer they have not read.
    answered: BTreeSet<RunKey>,
    /// What the member asks of their runs there while they look at them, the one asked first first.
    asks: Vec<GivenAsk>,
    /// What the member asks of how its runs work, the one asked first first.
    setup_asks: Vec<GivenSetupAsk>,
}

/// Something asked of the machine of a run.
#[derive(Serialize)]
struct GivenAsk {
    id: RunAskId,
    run: RunKey,
    #[serde(flatten)]
    want: RunWant,
}

/// Something asked of the checkout about its setup.
#[derive(Serialize)]
struct GivenSetupAsk {
    id: SetupAskId,
    #[serde(flatten)]
    want: SetupWant,
}

impl From<SetupAsk> for GivenSetupAsk {
    fn from(SetupAsk { id, want, .. }: SetupAsk) -> Self {
        Self { id, want }
    }
}

impl From<RunAsk> for GivenAsk {
    fn from(RunAsk { id, run, want }: RunAsk) -> Self {
        Self { id, run, want }
    }
}

/// An order, as the machine that carries it out reads it.
#[derive(Serialize)]
struct GivenOrder {
    id: RunOrderId,
    #[serde(flatten)]
    work: OrderedWork,
}

/// What is to be done.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum OrderedWork {
    Start {
        item: ItemId,
        /// The areas the run is to claim.
        areas: BTreeSet<QualifiedArea>,
        /// What the item said to the member who asked.
        seen: ItemDigest,
        /// The branch the run is to work from; absent for the one the machine's settings name.
        #[serde(skip_serializing_if = "Option::is_none")]
        base: Option<BranchName>,
        /// The profile whose agents are to do the work; absent for those the machine gives a run
        /// that names none.
        #[serde(skip_serializing_if = "Option::is_none")]
        profile: Option<ProfileName>,
        /// The pipeline the run is to follow; absent for the one the machine chooses.
        #[serde(skip_serializing_if = "Option::is_none")]
        pipeline: Option<PipelineName>,
        /// The run that was begun; absent until the order is taken.
        #[serde(skip_serializing_if = "Option::is_none")]
        run: Option<RunKey>,
    },
    Stop {
        run: RunKey,
    },
    Resume {
        run: RunKey,
    },
    BringInBase {
        run: RunKey,
    },
}

impl GivenOrder {
    fn of(order: RunOrder) -> Self {
        let begun = match order.state {
            OrderState::Taken { run, .. } => run,
            OrderState::Waiting | OrderState::Refused { .. } => None,
        };
        Self {
            id: order.id,
            work: match order.wanted {
                Wanted::Start {
                    item,
                    areas,
                    seen,
                    base,
                    profile,
                    pipeline,
                } => OrderedWork::Start {
                    item,
                    areas,
                    seen,
                    base,
                    profile,
                    pipeline,
                    run: begun,
                },
                Wanted::Stop { run } => OrderedWork::Stop { run },
                Wanted::Resume { run } => OrderedWork::Resume { run },
                Wanted::BringInBase { run } => OrderedWork::BringInBase { run },
            },
        }
    }
}

impl ListenerAnswer {
    fn of(orders: ListenerOrders) -> Self {
        let given = |orders: Vec<RunOrder>| orders.into_iter().map(GivenOrder::of).collect();
        Self {
            waiting: given(orders.waiting),
            taken: given(orders.taken),
            answered: orders.answered,
            asks: orders.asks.into_iter().map(GivenAsk::from).collect(),
            setup_asks: orders
                .setup_asks
                .into_iter()
                .map(GivenSetupAsk::from)
                .collect(),
        }
    }
}

/// Hears that a checkout of the caller's listens, and answers what it was asked.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a segment that is no checkout token and
/// for a field that breaks its rule; the answer for the use case's failure.
pub async fn listen(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<ListenBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let checkout = checkout_in_path(&segment)?;
    let Json(body) = body?;
    let input = body.input(checkout)?;
    let orders = state.app.run_listeners.listen(&actor, input).await?;
    Ok(reply(StatusCode::OK, &ListenerAnswer::of(orders)))
}

/// Hears that a checkout of the caller's listens no more; said again, it changes nothing.
///
/// # Errors
/// `forbidden` for an integration; `invalid_request` for a segment that is no checkout token; the
/// answer for the use case's failure.
pub async fn leave(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let checkout = checkout_in_path(&segment)?;
    state.app.run_listeners.leave(&actor, &checkout).await?;
    Ok(reply(StatusCode::OK, &Done {}))
}
