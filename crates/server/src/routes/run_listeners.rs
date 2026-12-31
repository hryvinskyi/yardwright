//! `PUT` and `DELETE /v1/run-listeners/{checkout}`: a checkout says that its machine listens for what
//! its member asks from the browser, and hears what was asked; and that it listens no more.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use yw_app::use_cases::{ListenInput, ListenerOrders};
use yw_domain::area::QualifiedArea;
use yw_domain::commit::CommitSha;
use yw_domain::ids::{ItemId, RunAskId, RunOrderId, SetupAskId};
use yw_domain::program::ProgramVersion;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_domain::run::RunKey;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::ask::{RunAsk, RunWant};
use yw_domain::run::listener::{MachineLack, RestingRuns};
use yw_domain::run::order::{ItemDigest, OrderState, RunOrder, Wanted};
use yw_domain::run::pipeline::{AnswerOnly, PipelineName};
use yw_domain::run::setup::{SetupAsk, SetupWant};
use yw_domain::run::start_point::{NewBranchName, OpensAs, StartsFrom};
use yw_domain::session::CheckoutToken;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{
    MachineBody, checkout_in_path, made_run, parse, parse_required, required, shaped,
};
use crate::http::AppState;
use crate::versions::named_version;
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
    answer_only: Vec<String>,
    #[serde(default)]
    shows_setup: bool,
    #[serde(default)]
    takes_commands: bool,
    #[serde(default)]
    names_files: bool,
    #[serde(default)]
    begins_from: bool,
    #[serde(default)]
    ends_and_checks: bool,
    #[serde(default)]
    keeps_candidates: bool,
}

impl ListenBody {
    /// What the `checkout` says of itself, whose client is of this `version`.
    fn input(
        self,
        checkout: CheckoutToken,
        version: Option<ProgramVersion>,
    ) -> Result<ListenInput, ApiError> {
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
        let answer_only = self
            .answer_only
            .iter()
            .map(|name| parse("answer_only", name, PipelineName::parse))
            .collect::<Result<BTreeSet<_>, _>>()?;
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
            answer_only: AnswerOnly::new(answer_only)
                .map_err(|error| ApiError::invalid_field("answer_only", &error))?,
            shows_setup: self.shows_setup,
            takes_commands: self.takes_commands,
            names_files: self.names_files,
            begins_from: self.begins_from,
            ends_and_checks: self.ends_and_checks,
            keeps_candidates: self.keeps_candidates,
            version,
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
    /// A start that only a machine which begins runs from elsewhere than their base can carry out. An
    /// older one knows no such kind, and so begins no other run than the one that was asked for.
    StartFrom {
        item: ItemId,
        /// The areas the run is to claim.
        areas: BTreeSet<QualifiedArea>,
        /// What the item said to the member who asked.
        seen: ItemDigest,
        /// The branch the run is to work from; absent for the one the machine's settings name, and when
        /// `from` says where it begins.
        #[serde(skip_serializing_if = "Option::is_none")]
        base: Option<BranchName>,
        /// The profile whose agents are to do the work; absent for those the machine gives a run
        /// that names none.
        #[serde(skip_serializing_if = "Option::is_none")]
        profile: Option<ProfileName>,
        /// The pipeline the run is to follow; absent for the one the machine chooses.
        #[serde(skip_serializing_if = "Option::is_none")]
        pipeline: Option<PipelineName>,
        /// Where the run is to begin; absent for its base.
        #[serde(skip_serializing_if = "Option::is_none")]
        from: Option<StartsFrom>,
        /// What the branch of the run is to be called; absent for the name the machine makes.
        #[serde(skip_serializing_if = "Option::is_none")]
        branch: Option<NewBranchName>,
        /// How the run is to open its pull request; absent for the way the machine's settings name.
        #[serde(skip_serializing_if = "Option::is_none")]
        opens: Option<OpensAs>,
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
    Publish {
        run: RunKey,
    },
    Retarget {
        run: RunKey,
        /// The branch its pull request is to go into.
        base: BranchName,
        /// Whether that goes there already.
        moved: bool,
    },
    GoOnFrom {
        run: RunKey,
        /// The commit the member agreed to go on from.
        head: CommitSha,
    },
}

impl GivenOrder {
    fn of(order: RunOrder) -> Self {
        let begun = match order.state {
            OrderState::Taken { run, .. } => run,
            OrderState::Waiting | OrderState::Refused { .. } => None,
        };
        let is_for_a_newer_yw = order.wanted.needs_begins_from();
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
                    from,
                    branch,
                    opens,
                } if is_for_a_newer_yw => OrderedWork::StartFrom {
                    item,
                    areas,
                    seen,
                    base,
                    profile,
                    pipeline,
                    from,
                    branch,
                    opens,
                    run: begun,
                },
                Wanted::Start {
                    item,
                    areas,
                    seen,
                    base,
                    profile,
                    pipeline,
                    from: _,
                    branch: _,
                    opens: _,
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
                Wanted::Publish { run } => OrderedWork::Publish { run },
                Wanted::Retarget { run, base, moved } => OrderedWork::Retarget { run, base, moved },
                Wanted::GoOnFrom { run, head } => OrderedWork::GoOnFrom { run, head },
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
    headers: HeaderMap,
    body: Result<Json<ListenBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    let Path(segment) = path?;
    let checkout = checkout_in_path(&segment)?;
    let Json(body) = body?;
    let input = body.input(checkout, named_version(&headers))?;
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

#[cfg(test)]
mod tests {
    use serde_json::json;
    use time::OffsetDateTime;

    use yw_domain::commit::CommitSha;
    use yw_domain::ids::MemberId;
    use yw_domain::run::start_point::{NewBranchName, OpensAs, StartsFrom};
    use yw_domain::session::HostName;

    use super::*;

    /// What a `yw` reads that knows no other orders than these: it leaves out what it does not know of
    /// one it does.
    #[derive(Debug, PartialEq, Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    enum KnownBefore {
        Start { item: u64 },
        Stop { run: String },
        Resume { run: String },
        BringInBase { run: String },
    }

    fn run() -> RunKey {
        RunKey::parse("r-0123456789ab").unwrap()
    }

    fn start(from: Option<StartsFrom>, branch: Option<&str>, opens: Option<OpensAs>) -> Wanted {
        Wanted::Start {
            item: ItemId(42),
            areas: BTreeSet::new(),
            seen: ItemDigest::parse(&"a".repeat(64)).unwrap(),
            base: None,
            profile: None,
            pipeline: None,
            from,
            branch: branch.map(|name| NewBranchName::parse(name).unwrap()),
            opens,
        }
    }

    /// An order for `wanted` as it is given to a machine that waits for it.
    fn given(wanted: Wanted) -> Value {
        let order = RunOrder {
            id: RunOrderId(7),
            member: MemberId(11),
            listener: CheckoutToken::parse(&"a".repeat(32)).unwrap(),
            host: HostName::parse("alice-mac").unwrap(),
            wanted,
            placed_at: OffsetDateTime::UNIX_EPOCH,
            state: OrderState::Waiting,
        };
        serde_json::to_value(GivenOrder::of(order)).unwrap()
    }

    #[test]
    fn a_yw_that_begins_runs_from_their_base_alone_reads_no_order_to_begin_one_otherwise() {
        let known = |wanted| serde_json::from_value::<KnownBefore>(given(wanted)).ok();
        assert_eq!(
            known(start(None, None, None)),
            Some(KnownBefore::Start { item: 42 })
        );
        for newer in [
            start(Some(StartsFrom::Run(run())), None, None),
            start(None, Some("alice/42-round"), None),
            start(None, None, Some(OpensAs::Draft)),
        ] {
            assert_eq!(known(newer.clone()), None, "{newer:?}");
        }
    }

    #[test]
    fn an_order_only_a_newer_yw_knows_is_given_with_all_it_says() {
        let base = BranchName::parse("release").unwrap();
        let head = CommitSha::parse(&"c".repeat(40)).unwrap();
        for (wanted, told) in [
            (
                start(
                    Some(StartsFrom::Run(run())),
                    Some("alice/42-round"),
                    Some(OpensAs::Ready),
                ),
                json!({
                    "id": 7, "kind": "start_from", "item": 42, "areas": [], "seen": "a".repeat(64),
                    "from": {"run": run()}, "branch": "alice/42-round", "opens": "ready",
                }),
            ),
            (
                Wanted::Publish { run: run() },
                json!({"id": 7, "kind": "publish", "run": run()}),
            ),
            (
                Wanted::Retarget {
                    run: run(),
                    base,
                    moved: true,
                },
                json!({
                    "id": 7, "kind": "retarget", "run": run(), "base": "release", "moved": true,
                }),
            ),
            (
                Wanted::GoOnFrom {
                    run: run(),
                    head: head.clone(),
                },
                json!({"id": 7, "kind": "go_on_from", "run": run(), "head": head}),
            ),
        ] {
            assert_eq!(given(wanted), told);
        }
    }
}
