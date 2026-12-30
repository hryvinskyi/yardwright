//! What a member asks of their own machines from the browser: to start a run of an item, to stop a
//! run, and to have one go on.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{ItemId, RunOrderId};
use yw_domain::radar::BranchName;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::listener::{RunListener, RunMachine};
use yw_domain::run::order::{ItemDigest, OrderStanding, OrderState, RunOrder, Wanted};
use yw_domain::run::pipeline::PipelineName;
use yw_domain::run::start_point::{NewBranchName, OpensAs, StartsFrom};
use yw_domain::run::{KeptRun, RunKey, RunState};
use yw_domain::session::{CheckoutToken, HostName};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing, RunOrderRefused};
use crate::ports::{Clock, IdGen, Store, StoreError};
use crate::use_cases::common::resolve_areas;
use crate::use_cases::run_start::{BeginsIn, StartScene};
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
        /// Where the run is to begin; `None` for its base. What goes together with it
        /// [has a rule](yw_domain::run::start_point::go_together).
        from: Option<StartsFrom>,
        /// What the branch of the run is to be called; `None` for the name the machine makes.
        branch: Option<NewBranchName>,
        /// How the run is to open its pull request; `None` for the way the machine's settings name.
        opens: Option<OpensAs>,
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
    /// That the work a run of theirs kept and did not show is checked, reviewed and shown in its pull
    /// request.
    Publish {
        /// The run.
        run: RunKey,
    },
    /// That the pull request of a run of theirs gets another base.
    Retarget {
        /// The run.
        run: RunKey,
        /// The branch it is to go into.
        base: BranchName,
        /// Whether it goes there already, as somebody changed it on the forge.
        moved: bool,
    },
    /// That a run of theirs goes on from commits that others pushed to its pull request.
    GoOnFrom {
        /// The run.
        run: RunKey,
        /// The last of them, by its full name, as the member saw it.
        head: CommitSha,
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
    /// Why it goes on waiting though its checkout listens; `None` when nothing is known to hold it up.
    pub held_up: Option<RunOrderRefused>,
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
    /// for another member's run, the one a start is to begin from included, in the words of one that
    /// does not exist; [`AppError::ItemClosed`]
    /// for a start on a closed item; [`AppError::Area`] for an area that does not resolve;
    /// [`AppError::RunOrder`] when the machine does not listen or its `yw` is too old for this, the same
    /// was asked already, the run is over, its pull request does not wait for the caller and the order
    /// is about that, or for a start when a claim or a run of the caller is in its way, the item says
    /// something else than its member read, the machine names no such profile or it offers no such
    /// pipeline;
    /// [`AppError::ProjectMoved`] when the project moved to another server; [`AppError::Store`] when
    /// the store fails.
    pub async fn place(&self, actor: &Actor, ask: RunOrderAsk) -> Result<ShownOrder, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let project = actor.project;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let heard = work.run_listeners_of(project, actor.member).await?;
        let (wanted, item, addressee) = match ask {
            RunOrderAsk::Start {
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
                let scene =
                    StartScene::read(&mut work, &self.hot_rules, actor.member, item).await?;
                if let Some(StartsFrom::Run(run)) = &from {
                    own_run(&mut work, actor, run.clone()).await?;
                }
                let begins = BeginsIn::of(from.as_ref(), &listener, &heard)?;
                if let Some(refused) = scene.refusal(&seen, begins, now) {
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
                    from,
                    branch,
                    opens,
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
            RunOrderAsk::Publish { run } => {
                let (item, addressee) = where_its_pull_waits(&mut work, actor, &run).await?;
                (Wanted::Publish { run }, item, addressee)
            }
            RunOrderAsk::Retarget { run, base, moved } => {
                let (item, addressee) = where_its_pull_waits(&mut work, actor, &run).await?;
                (Wanted::Retarget { run, base, moved }, item, addressee)
            }
            RunOrderAsk::GoOnFrom { run, head } => {
                let (item, addressee) = where_its_pull_waits(&mut work, actor, &run).await?;
                (Wanted::GoOnFrom { run, head }, item, addressee)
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
        let listener = addressee.able(
            &heard,
            now,
            |one| one.can_do(&wanted),
            |host| RunOrderRefused::StartsUnsupported { host },
        )?;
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
        Ok(shown(order, item, &heard, now))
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
            orders.push(shown(order, item, &listeners, now));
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

    /// As [`Self::listening`], of those alone that `can` do it. When only others listen, the refusal is
    /// the one of a `yw` that is `too_old`, on the machine it names.
    pub(super) fn able<'a>(
        &self,
        heard: &'a [RunListener],
        now: OffsetDateTime,
        can: impl Fn(&RunListener) -> bool,
        too_old: impl FnOnce(HostName) -> RunOrderRefused,
    ) -> Result<&'a RunListener, RunOrderRefused> {
        let able = heard.iter().filter(|one| can(one));
        self.listening(able, now).or_else(|_| {
            let older = self.listening(heard, now)?;
            Err(too_old(older.machine.host.clone()))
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

/// As [`where_it_goes_on`], for a run whose pull request waits for the caller.
async fn where_its_pull_waits(
    work: &mut Work,
    actor: &Actor,
    run: &RunKey,
) -> Result<(ItemId, Addressee), AppError> {
    let kept = run_that_goes_on(work, actor, run).await?;
    if kept.report.standing.state != RunState::WaitingForPerson {
        return Err(RunOrderRefused::NotWaiting { run: kept.run }.into());
    }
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

/// The order as its member is shown it, given their checkouts that were `heard`.
fn shown(order: RunOrder, item: ItemId, heard: &[RunListener], now: OffsetDateTime) -> ShownOrder {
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
    let standing = order.standing(now);
    ShownOrder {
        held_up: (standing == OrderStanding::Waiting)
            .then(|| too_old_for(&order, heard, now))
            .flatten(),
        standing,
        order,
        item,
        run,
    }
}

/// That the checkout an order waits for listens and its `yw` is too old for the order.
fn too_old_for(
    order: &RunOrder,
    heard: &[RunListener],
    now: OffsetDateTime,
) -> Option<RunOrderRefused> {
    let its_own = heard.iter().find(|one| one.checkout == order.listener)?;
    let is_too_old = its_own.is_listening(now) && !its_own.can_do(&order.wanted);
    is_too_old.then(|| RunOrderRefused::StartsUnsupported {
        host: its_own.machine.host.clone(),
    })
}
