//! `GET /ui/api/run-control`, `POST /ui/api/run-orders` and `DELETE /ui/api/run-orders/{id}`: the
//! checkouts of the member that listen, and what the member asks of them. Each member reads and
//! changes their own alone.

use std::collections::{BTreeMap, BTreeSet};

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;

use yw_app::use_cases::{RunControl, RunOrderAsk, ShownOrder};
use yw_domain::commit::CommitSha;
use yw_domain::ids::{ItemId, RunOrderId};
use yw_domain::program::ProgramVersion;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_domain::report::MachineId;
use yw_domain::run::agents::{
    AgentChoice, MachineAgents, ProfileName, Reviewer, RunAgent, RunAgents,
};
use yw_domain::run::listener::{MachineLack, RestingRuns, RunListener};
use yw_domain::run::order::{ItemDigest, OrderState, Wanted};
use yw_domain::run::pipeline::{
    AnswerOnly, MachinePipelines, PipelineChoice, PipelineName, PipelineTitle,
};
use yw_domain::run::start_point::{
    Began, NewBranchName, OpensAs, StartMisfit, StartsFrom, go_together,
};
use yw_domain::run::{RunKey, RunReason};
use yw_domain::session::{CheckoutToken, HostName};

use crate::auth::Authed;
use crate::error::{ApiError, sentence};
use crate::fields::{item_in_body, made_run, parse, run_order_in_path, shaped};
use crate::http::AppState;
use crate::ui::language::refusal_words;
use crate::versions::ClientVersions;
use crate::views::{Done, reply};

/// Where a run can begin that does not begin from its base.
const FROM: &str = "it is a 'pull' with its 'pr', written '<owner>/<name>#<number>', the 'head' it showed, the 'way', 'go_on' or 'beside', and what was 'agreed', or the key of a 'run'";

/// How a run opens its pull request.
const OPENS: &str = "it is 'draft' or 'ready'";

/// The answer of `GET /ui/api/run-control`.
#[derive(Serialize)]
struct ControlView {
    /// The checkouts that listen now.
    listeners: Vec<ListenerView>,
    /// What was asked and is not done, the latest first.
    orders: Vec<OrderView>,
}

/// A checkout that listens.
#[derive(Serialize)]
struct ListenerView {
    /// What an order names it by.
    listener: CheckoutToken,
    /// The machine it is on.
    machine: MachineId,
    /// The machine's name.
    host: HostName,
    /// The repository checked out.
    repository: RepoId,
    /// How many more runs may begin there now.
    room: u32,
    /// The runs that rest there.
    resting: RestingRuns,
    /// What the machine lacks to open a run's pull request: `forge_tool` or `forge_sign_in`.
    lacks: BTreeSet<MachineLack>,
    /// The agents a run can be started with there: first those of a run that names no profile, then
    /// each profile's. Empty when the machine does not say.
    agents: Vec<AgentsView>,
    /// The pipelines its machine names, by name. Empty when the machine does not say.
    pipelines: Vec<PipelineView>,
    /// Whether it shows and changes how its runs work when the member asks.
    shows_setup: bool,
    /// Whether it takes commands from the member's browser.
    takes_commands: bool,
    /// Whether it names the files of its trees when the member asks.
    names_files: bool,
    /// Whether it begins a run from a pull request or another run, names its branch and says how it opens
    /// its pull request, and does what else came with that. Without it such an order or ask is refused.
    begins_from: bool,
    /// Whether it ends when the member asks it to, and looks its machine over for them.
    ends_and_checks: bool,
    /// Whether it tells of the candidates that its machine checks, and checks and publishes them, when the
    /// member asks.
    keeps_candidates: bool,
    /// The version of its `yw`; `None` when it named none.
    version: Option<ProgramVersion>,
    /// The version it is told to update to; `None` when it is not older than that, and when this server
    /// recommends none.
    newer_version: Option<String>,
}

/// Agents a run can be started with.
#[derive(Serialize)]
struct AgentsView {
    /// The profile that names them; `None` for those of a run that names none.
    profile: Option<ProfileName>,
    /// The one that does the work; `None` when no run can work with them.
    implementer: Option<RunAgent>,
    /// The one that reviews it; `None` when nobody does.
    reviewer: Option<RunAgent>,
    /// Why nobody can review the work of a run that could start without it, a sentence.
    unreviewed: Option<String>,
    /// Why no run can work with them, a sentence.
    why: Option<String>,
}

/// A pipeline that a machine names.
#[derive(Serialize)]
struct PipelineView {
    /// What an order names it by.
    name: PipelineName,
    /// What it is for; `None` when no run can follow it.
    title: Option<PipelineTitle>,
    /// Why no run can follow it; `None` when one can.
    why: Option<&'static str>,
    /// Whether a run by it opens no pull request, so that one can start on a machine that lacks what opens
    /// one.
    answer_only: bool,
}

/// An order.
#[derive(Serialize)]
struct OrderView {
    id: RunOrderId,
    /// `start`, `stop`, `resume`, `bring_in_base`, `publish`, `retarget` or `go_on_from`.
    kind: &'static str,
    /// The item it is about, or the one its run was started for.
    item: ItemId,
    /// The run it is about, or the one it began.
    run: Option<RunKey>,
    /// The checkout it is for.
    listener: CheckoutToken,
    /// The name of that checkout's machine.
    host: HostName,
    /// `waiting`, `lapsed`, `taken`, `unheard` or `refused`.
    standing: &'static str,
    /// A sentence: for a refused one why it was not carried out, and for one that waits what holds it up
    /// though its checkout listens; `None` when there is nothing to say.
    why: Option<String>,
    /// What a start was asked for with; `None` for any other order.
    asked: Option<AskedView>,
    /// When it was asked.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    placed_at: OffsetDateTime,
}

/// What a start was asked for with, for the member to ask for another like it. What they did not choose is
/// left out: the machine decides it. Nothing of what they agreed to is in it, as that was for the one start.
#[derive(Serialize)]
struct AskedView {
    #[serde(flatten)]
    began: Began,
    #[serde(skip_serializing_if = "Option::is_none")]
    pipeline: Option<PipelineName>,
    #[serde(skip_serializing_if = "Option::is_none")]
    branch: Option<NewBranchName>,
    #[serde(skip_serializing_if = "Option::is_none")]
    opens: Option<OpensAs>,
}

/// The answer of `POST /ui/api/run-orders`.
#[derive(Serialize)]
struct PlacedView {
    order: OrderView,
}

impl AgentsView {
    fn of(profile: Option<ProfileName>, choice: AgentChoice) -> Self {
        let said = |why: &RunReason| Some(sentence(why.as_str()));
        let (implementer, reviewer, unreviewed, why) = match choice {
            AgentChoice::Ready(RunAgents {
                implementer,
                reviewer,
            }) => match reviewer {
                Reviewer::Ready(agent) => (Some(implementer), Some(agent), None, None),
                Reviewer::Unneeded => (Some(implementer), None, None, None),
                Reviewer::Unready(why) => (Some(implementer), None, said(&why), None),
            },
            AgentChoice::Unready(why) => (None, None, None, said(&why)),
        };
        Self {
            profile,
            implementer,
            reviewer,
            unreviewed,
            why,
        }
    }

    fn all(agents: MachineAgents) -> Vec<Self> {
        let named = BTreeMap::from(agents.profiles).into_iter();
        let named = named.map(|(name, choice)| Self::of(Some(name), choice));
        std::iter::once(Self::of(None, agents.usual))
            .chain(named)
            .collect()
    }
}

impl PipelineView {
    fn of(name: PipelineName, choice: PipelineChoice, answer_only: &AnswerOnly) -> Self {
        let (title, why) = match choice {
            PipelineChoice::Fit(title) => (Some(title), None),
            PipelineChoice::Unfit => (
                None,
                Some(tr!(
                    "Its description does not fit. yw run pipelines says why on that machine."
                )),
            ),
        };
        Self {
            answer_only: answer_only.has(&name),
            name,
            title,
            why,
        }
    }

    fn all(pipelines: MachinePipelines, answer_only: &AnswerOnly) -> Vec<Self> {
        let named = BTreeMap::from(pipelines).into_iter();
        named
            .map(|(name, choice)| Self::of(name, choice, answer_only))
            .collect()
    }
}

impl ListenerView {
    fn of(listener: RunListener, versions: &ClientVersions) -> Self {
        let version = listener.version.as_ref();
        let newer_version = version.and_then(|version| versions.newer_than(version));
        Self {
            listener: listener.checkout,
            machine: listener.machine.id,
            host: listener.machine.host,
            repository: listener.repository,
            room: listener.room,
            resting: listener.resting,
            lacks: listener.lacks,
            agents: listener.agents.map_or_else(Vec::new, AgentsView::all),
            pipelines: listener.pipelines.map_or_else(Vec::new, |pipelines| {
                PipelineView::all(pipelines, &listener.answer_only)
            }),
            shows_setup: listener.shows_setup,
            takes_commands: listener.takes_commands,
            names_files: listener.names_files,
            begins_from: listener.begins_from,
            ends_and_checks: listener.ends_and_checks,
            keeps_candidates: listener.keeps_candidates,
            newer_version: newer_version.map(ToString::to_string),
            version: listener.version,
        }
    }
}

impl OrderView {
    fn of(shown: ShownOrder) -> Self {
        let order = shown.order;
        let (kind, asked) = match order.wanted {
            Wanted::Start {
                base,
                profile,
                pipeline,
                from,
                branch,
                opens,
                ..
            } => {
                let from = from.as_ref().map(Into::into);
                let began = Began {
                    base,
                    profile,
                    from,
                };
                let asked = AskedView {
                    began,
                    pipeline,
                    branch,
                    opens,
                };
                ("start", Some(asked))
            }
            Wanted::Stop { .. } => ("stop", None),
            Wanted::Resume { .. } => ("resume", None),
            Wanted::BringInBase { .. } => ("bring_in_base", None),
            Wanted::Publish { .. } => ("publish", None),
            Wanted::Retarget { .. } => ("retarget", None),
            Wanted::GoOnFrom { .. } => ("go_on_from", None),
        };
        Self {
            id: order.id,
            kind,
            item: shown.item,
            run: shown.run,
            listener: order.listener,
            host: order.host,
            standing: shown.standing.name(),
            why: match order.state {
                OrderState::Refused { why, .. } => Some(sentence(why.as_str())),
                OrderState::Waiting | OrderState::Taken { .. } => shown
                    .held_up
                    .map(|refused| sentence(&refusal_words(&refused.into()))),
            },
            asked,
            placed_at: order.placed_at,
        }
    }
}

impl ControlView {
    fn of(control: RunControl, versions: &ClientVersions) -> Self {
        Self {
            listeners: control
                .listeners
                .into_iter()
                .map(|listener| ListenerView::of(listener, versions))
                .collect(),
            orders: control.orders.into_iter().map(OrderView::of).collect(),
        }
    }
}

/// The body of `POST /ui/api/run-orders`. It names what is to be done and nothing of how: a machine
/// is never handed a command, a path or a setting from here.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum OrderBody {
    /// Begin a run of an item.
    Start {
        /// The item.
        item: u64,
        /// The areas the run is to claim, `repo:area`.
        areas: Vec<String>,
        /// The checkout to run it in.
        listener: String,
        /// The digest of the item as the member read it.
        seen: String,
        /// The branch to work from; the one the machine's settings name when it is left out.
        base: Option<String>,
        /// The profile whose agents are to do the work; those the machine gives a run that names
        /// none when it is left out.
        profile: Option<String>,
        /// The pipeline the run is to follow; the one the machine chooses when it is left out.
        pipeline: Option<String>,
        /// Where the run is to begin; its base when it is left out.
        from: Option<Value>,
        /// The name of the branch it makes; one the machine makes when it is left out.
        branch: Option<String>,
        /// Whether it opens its pull request as a `draft` or `ready`; the way the machine's settings
        /// name when it is left out.
        opens: Option<Value>,
    },
    /// Stop a run.
    Stop {
        /// Its key.
        run: String,
    },
    /// Have a run that rests go on.
    Resume {
        /// Its key.
        run: String,
    },
    /// Bring what the base got into the branch of a run.
    BringInBase {
        /// Its key.
        run: String,
    },
    /// Check, review and show the work a run kept and did not show in its pull request.
    Publish {
        /// Its key.
        run: String,
    },
    /// Give the pull request of a run another base.
    Retarget {
        /// Its key.
        run: String,
        /// The branch it is to go into.
        base: String,
        /// Whether it goes there already; not when it is left out.
        #[serde(default)]
        moved: bool,
    },
    /// Have a run go on from commits that others pushed to its pull request.
    GoOnFrom {
        /// Its key.
        run: String,
        /// The last of them, by its full name.
        head: String,
    },
}

impl OrderBody {
    fn ask(self) -> Result<RunOrderAsk, ApiError> {
        Ok(match self {
            Self::Start {
                item,
                areas,
                listener,
                seen,
                base,
                profile,
                pipeline,
                from,
                branch,
                opens,
            } => {
                let base = base.map(|base| parse("base", &base, BranchName::parse_base));
                let base = base.transpose()?;
                let from = from.map(|from| shaped::<StartsFrom>("from", from, FROM));
                let from = from.transpose()?;
                let branch = branch.map(|branch| parse("branch", &branch, NewBranchName::parse));
                let branch = branch.transpose()?;
                let opens = opens.map(|opens| shaped::<OpensAs>("opens", opens, OPENS));
                let opens = opens.transpose()?;
                go_together(base.as_ref(), from.as_ref(), branch.as_ref(), opens)
                    .map_err(|misfit| ApiError::invalid_field(field_of(misfit), &misfit))?;
                RunOrderAsk::Start {
                    item: item_in_body("item", Some(item))?,
                    areas,
                    listener: parse("listener", &listener, CheckoutToken::parse)?,
                    seen: parse("seen", &seen, ItemDigest::parse)?,
                    base,
                    profile: profile
                        .map(|profile| parse("profile", &profile, ProfileName::parse))
                        .transpose()?,
                    pipeline: pipeline
                        .map(|pipeline| parse("pipeline", &pipeline, PipelineName::parse))
                        .transpose()?,
                    from,
                    branch,
                    opens,
                }
            }
            Self::Stop { run } => RunOrderAsk::Stop {
                run: parse("run", &run, made_run)?,
            },
            Self::Resume { run } => RunOrderAsk::Resume {
                run: parse("run", &run, made_run)?,
            },
            Self::BringInBase { run } => RunOrderAsk::BringInBase {
                run: parse("run", &run, made_run)?,
            },
            Self::Publish { run } => RunOrderAsk::Publish {
                run: parse("run", &run, made_run)?,
            },
            Self::Retarget { run, base, moved } => RunOrderAsk::Retarget {
                run: parse("run", &run, made_run)?,
                base: parse("base", &base, BranchName::parse_base)?,
                moved,
            },
            Self::GoOnFrom { run, head } => RunOrderAsk::GoOnFrom {
                run: parse("run", &run, made_run)?,
                head: parse("head", &head, CommitSha::parse_full)?,
            },
        })
    }
}

/// The field a page shows the misfit beside.
const fn field_of(misfit: StartMisfit) -> &'static str {
    match misfit {
        StartMisfit::Base => "base",
        StartMisfit::Branch => "branch",
        StartMisfit::Opens => "opens",
        StartMisfit::Run => "from",
    }
}

/// `GET /ui/api/run-control`: the member's checkouts that listen, and what the member asked.
///
/// # Errors
/// The answer for the use case's failure.
pub async fn control(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let control = state.app.run_orders.shown(&actor).await?;
    Ok(reply(
        StatusCode::OK,
        &ControlView::of(control, &state.versions),
    ))
}

/// `POST /ui/api/run-orders`: asks a machine of the member's to start a run, to stop one, to have one
/// go on or to have one work at its pull request.
///
/// # Errors
/// `invalid_request` for a field that breaks its rule; `not_found` for an unknown item, for a run
/// there is not and for another member's; the answer for the use case's refusal.
pub async fn place(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<OrderBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(body) = body?;
    let placed = state.app.run_orders.place(&actor, body.ask()?).await?;
    let order = OrderView::of(placed);
    Ok(reply(StatusCode::CREATED, &PlacedView { order }))
}

/// `DELETE /ui/api/run-orders/{id}`: takes back what no machine has taken, or puts away what came to
/// nothing.
///
/// # Errors
/// `not_found` for an order there is not and for another member's; `run_order_taken` while its
/// machine carries it out; the answer for the use case's failure.
pub async fn withdraw(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path(segment) = path?;
    let id = run_order_in_path(&segment)?;
    state.app.run_orders.withdraw(&actor, id).await?;
    Ok(reply(StatusCode::OK, &Done {}))
}
