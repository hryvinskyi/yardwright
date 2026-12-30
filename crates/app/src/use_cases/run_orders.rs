//! What a member asks of their own machines from the browser: to start a run of an item, to stop a
//! run, and to have one go on.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{ItemId, RunOrderId};
use yw_domain::radar::BranchName;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::listener::{RunListener, RunMachine};
use yw_domain::run::order::{ItemDigest, OrderStanding, OrderState, RunOrder, Wanted};
use yw_domain::run::pipeline::PipelineName;
use yw_domain::run::{KeptRun, RunKey};
use yw_domain::session::CheckoutToken;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing, RunOrderRefused};
use crate::ports::{Clock, IdGen, Store, StoreError};
use crate::use_cases::common::resolve_areas;
use crate::use_cases::run_start::StartScene;
use crate::use_cases::run_steps::own_run;
use crate::work::Work;

/// What a member asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOrderAsk {
    /// A run of an item, in one of their checkouts that listen.
    Start {
        /// The item.
        item: ItemId,
        /// The areas the run is to claim, as a person names them: `repo:area`, or a bare name
        /// exactly one repository declares.
        areas: Vec<String>,
        /// The checkout.
        listener: CheckoutToken,
        /// What the item said to the member who asks.
        seen: ItemDigest,
        /// The branch to work from; `None` for the one the machine's settings name.
        base: Option<BranchName>,
        /// The profile whose agents are to do the work; `None` for those the machine gives a run
        /// that names none.
        profile: Option<ProfileName>,
        /// The pipeline the run is to follow; `None` for the one the machine chooses.
        pipeline: Option<PipelineName>,
    },
    /// The end of a run of theirs, on the machine it works on.
    Stop {
        /// The run.
        run: RunKey,
    },
    /// That a run of theirs goes on, on the machine it rests on.
    Resume {
        /// The run.
        run: RunKey,
    },
    /// That a run of theirs brings its base into its branch, on the machine it worked on.
    BringInBase {
        /// The run.
        run: RunKey,
    },
}

/// An order as its member is shown it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownOrder {
    /// The order.
    pub order: RunOrder,
    /// The item it is about: for an order about a run, the one that run was started for.
    pub item: ItemId,
    /// The run it is about: for a start, the one its machine took it with, and `None` before that.
    pub run: Option<RunKey>,
    /// Where it stands now.
    pub standing: OrderStanding,
}

/// What a member sees of their machines and of what they asked of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunControl {
    /// The checkouts that listen now.
    pub listeners: Vec<RunListener>,
    /// Every order that is kept, the one placed last first.
    pub orders: Vec<ShownOrder>,
}

/// Takes, shows and takes back what a member asks of their own machines.
pub struct RunOrders {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    hot_rules: Arc<HotRuleRegistry>,
}

impl RunOrders {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            hot_rules: deps.hot_rules.clone(),
        }
    }

    /// Places an order for a machine of the caller that listens now. It takes the place of one that
    /// asked the same and is no longer open, and that of one that still waits as
    /// [`RunOrder::gives_way_to`] says.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item, and
    /// for another member's run in the words of one that does not exist; [`AppError::ItemClosed`]
    /// for a start on a closed item; [`AppError::Area`] for an area that does not resolve;
    /// [`AppError::RunOrder`] when the machine does not listen, the same was asked already, the run
    /// is over, or for a start when a claim or a run of the caller is in its way, the item says
    /// something else than its member read, the machine names no such profile or it offers no such
    /// pipeline;
    /// [`AppError::ProjectMoved`] when the project moved to another server; [`AppError::Store`] when
    /// the store fails.
    pub async fn place(&self, actor: &Actor, ask: RunOrderAsk) -> Result<ShownOrder, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let project = actor.project;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let (wanted, item, addressee) = match ask {
            RunOrderAsk::Start {
                item,
                areas,
                listener,
                seen,
                base,
                profile,
                pipeline,
            } => {
                let scene =
                    StartScene::read(&mut work, &self.hot_rules, actor.member, item).await?;
                if let Some(refused) = scene.refusal(&seen, now) {
                    return Err(refused);
                }
                let areas = resolve_areas(&scene.settings, &areas)?;
                let wanted = Wanted::Start {
                    item,
                    areas,
                    seen,
                    base,
                    profile,
                    pipeline,
                    from: None,
                    branch: None,
                    opens: None,
                };
                (wanted, item, Addressee::Checkout(listener))
            }
            RunOrderAsk::Stop { run } => {
                let (item, addressee) = where_it_goes_on(&mut work, actor, &run).await?;
                (Wanted::Stop { run }, item, addressee)
            }
            RunOrderAsk::Resume { run } => {
                let (item, addressee) = where_it_goes_on(&mut work, actor, &run).await?;
                (Wanted::Resume { run }, item, addressee)
            }
            RunOrderAsk::BringInBase { run } => {
                let (item, addressee) = where_it_goes_on(&mut work, actor, &run).await?;
                (Wanted::BringInBase { run }, item, addressee)
            }
        };
        for kept in work.run_orders_of(project, actor.member).await? {
            let gives_way = kept
                .gives_way_to(&wanted, now)
                .map_err(|refusal| RunOrderRefused::of(refusal, &kept))?;
            if gives_way {
                work.delete_run_order(project, kept.id).await?;
            }
        }
        let heard = work.run_listeners_of(project, actor.member).await?;
        let listener = addressee.listening(&heard, now)?;
        if let Wanted::Start {
            profile: Some(profile),
            ..
        } = &wanted
            && !listener.names(profile)
        {
            let (host, profile) = (listener.machine.host.clone(), profile.clone());
            return Err(RunOrderRefused::ProfileUnknown { host, profile }.into());
        }
        if let Wanted::Start {
            pipeline: Some(pipeline),
            ..
        } = &wanted
            && !listener.offers(pipeline)
        {
            let (host, pipeline) = (listener.machine.host.clone(), pipeline.clone());
            return Err(RunOrderRefused::PipelineUnknown { host, pipeline }.into());
        }
        let order = RunOrder {
            id: RunOrderId(self.ids.next()),
            member: actor.member,
            listener: listener.checkout.clone(),
            host: listener.machine.host.clone(),
            wanted,
            placed_at: now,
            state: OrderState::Waiting,
        };
        work.save_run_order(project, &order).await?;
        work.commit_quietly().await?;
        Ok(shown(order, item, now))
    }

    /// Takes back an order the caller placed, or puts away one that came to nothing.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an order there is not
    /// and for another member's; [`AppError::RunOrder`] while its machine is carrying it out;
    /// [`AppError::Store`] when the store fails.
    pub async fn withdraw(&self, actor: &Actor, id: RunOrderId) -> Result<(), AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let order = own_order(&mut work, actor, id).await?;
        order
            .withdraw(now)
            .map_err(|refusal| RunOrderRefused::of(refusal, &order))?;
        work.delete_run_order(actor.project, id).await?;
        work.commit_despite_move().await
    }

    /// The caller's checkouts that listen, and what they asked of them.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Unauthorized`] when the caller is no
    /// longer a member; [`AppError::Store`] when the store fails.
    pub async fn shown(&self, actor: &Actor) -> Result<RunControl, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let (project, member) = (actor.project, actor.member);
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let mut listeners = work.run_listeners_of(project, member).await?;
        listeners.retain(|listener| listener.is_listening(now));
        let mut orders = Vec::new();
        for order in work.run_orders_of(project, member).await?.into_iter().rev() {
            let item = match &order.wanted {
                Wanted::Start { item, .. } => *item,
                Wanted::Stop { run }
                | Wanted::Resume { run }
                | Wanted::BringInBase { run }
                | Wanted::Publish { run }
                | Wanted::Retarget { run, .. }
                | Wanted::GoOnFrom { run, .. } => {
                    started_for(&own_run(&mut work, actor, run.clone()).await?)?
                }
            };
            orders.push(shown(order, item, now));
        }
        Ok(RunControl { listeners, orders })
    }
}

/// Whom an order is for, or an ask about a run.
pub(super) enum Addressee {
    /// The checkout the member chose.
    Checkout(CheckoutToken),
    /// The checkout heard last on the machine a run works on: any of them there reaches the run.
    /// `None` when its reports name no machine.
    Machine(Option<RunMachine>),
}

impl Addressee {
    /// The one of `heard`, the member's checkouts, that the order goes to, when it listens at `now`.
    /// The refusal names the machine when one of them, or the run's reports, did.
    pub(super) fn listening<'a>(
        &self,
        heard: impl IntoIterator<Item = &'a RunListener>,
        now: OffsetDateTime,
    ) -> Result<&'a RunListener, RunOrderRefused> {
        let (chosen, host) = match self {
            Self::Checkout(checkout) => {
                let chosen = heard.into_iter().find(|one| one.checkout == *checkout);
                (chosen, chosen.map(|one| one.machine.host.clone()))
            }
            Self::Machine(machine) => {
                let machine = machine.as_ref();
                let there = heard
                    .into_iter()
                    .filter(|one| machine.is_some_and(|machine| one.machine.id == machine.id));
                (
                    there.max_by_key(|one| one.seen_at),
                    machine.map(|machine| machine.host.clone()),
                )
            }
        };
        chosen
            .filter(|one| one.is_listening(now))
            .ok_or(RunOrderRefused::NobodyListens { host })
    }

    /// As [`Self::listening`], of those alone that name files. When only others listen, the refusal says
    /// that their `yw` is too old.
    pub(super) fn naming_files<'a>(
        &self,
        heard: &'a [RunListener],
        now: OffsetDateTime,
    ) -> Result<&'a RunListener, RunOrderRefused> {
        let able = heard.iter().filter(|one| one.names_files);
        self.listening(able, now).or_else(|_| {
            let older = self.listening(heard, now)?;
            let host = older.machine.host.clone();
            Err(RunOrderRefused::FilesUnsupported { host })
        })
    }
}

/// The caller's order of this id. Another member's is reported as missing, so the answer never
/// confirms that it exists.
pub(super) async fn own_order(
    work: &mut Work,
    actor: &Actor,
    id: RunOrderId,
) -> Result<RunOrder, AppError> {
    let project = work.project_id();
    work.run_order(project, id)
        .await?
        .filter(|order| order.member == actor.member)
        .ok_or(AppError::NotFound(Missing::RunOrder(id)))
}

/// The caller's run of this key, unless it is over.
async fn run_that_goes_on(
    work: &mut Work,
    actor: &Actor,
    run: &RunKey,
) -> Result<KeptRun, AppError> {
    let kept = own_run(work, actor, run.clone()).await?;
    if kept.report.standing.state.is_over() {
        return Err(RunOrderRefused::RunOver { run: kept.run }.into());
    }
    Ok(kept)
}

/// The item of a run of the caller's that is not over, and the machine it works on.
async fn where_it_goes_on(
    work: &mut Work,
    actor: &Actor,
    run: &RunKey,
) -> Result<(ItemId, Addressee), AppError> {
    let kept = run_that_goes_on(work, actor, run).await?;
    let item = started_for(&kept)?;
    Ok((item, Addressee::Machine(kept.report.machine)))
}

/// The item a run was started for: the first of those it names, and it names one at least.
fn started_for(run: &KeptRun) -> Result<ItemId, AppError> {
    let first = run.report.items.all().first();
    first.map(|named| named.item).ok_or_else(|| {
        AppError::Store(StoreError::Corrupt {
            what: format!("run {} works on no item", run.run),
        })
    })
}

fn shown(order: RunOrder, item: ItemId, now: OffsetDateTime) -> ShownOrder {
    let run = match (&order.wanted, &order.state) {
        (
            Wanted::Stop { run }
            | Wanted::Resume { run }
            | Wanted::BringInBase { run }
            | Wanted::Publish { run }
            | Wanted::Retarget { run, .. }
            | Wanted::GoOnFrom { run, .. },
            _,
        ) => Some(run.clone()),
        (Wanted::Start { .. }, OrderState::Taken { run, .. }) => run.clone(),
        (Wanted::Start { .. }, OrderState::Waiting | OrderState::Refused { .. }) => None,
    };
    ShownOrder {
        standing: order.standing(now),
        order,
        item,
        run,
    }
}
