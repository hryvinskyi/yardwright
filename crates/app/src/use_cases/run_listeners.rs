//! The checkouts that listen for what their member asks from the browser: they say that they are
//! there, are given what is asked of them, and say how it went.

use std::collections::BTreeSet;
use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::first_steps::FirstStep;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::RunOrderId;
use yw_domain::program::ProgramVersion;
use yw_domain::repo::RepoId;
use yw_domain::run::agents::MachineAgents;
use yw_domain::run::ask::RunAsk;
use yw_domain::run::listener::{MachineLack, RestingRuns, RunListener, RunMachine};
use yw_domain::run::order::{OrderState, RunOrder, Wanted};
use yw_domain::run::pipeline::{AnswerOnly, MachinePipelines};
use yw_domain::run::setup::{SetupAnswer, SetupAsk, SetupWant};
use yw_domain::run::{RunKey, RunReason};
use yw_domain::session::CheckoutToken;

use crate::actor::Actor;
use crate::asks::{Asked, RunAsks, SetupAsks};
use crate::dependencies::Dependencies;
use crate::error::{AppError, RunOrderRefused};
use crate::ports::{Clock, Store, StoreError};
use crate::use_cases::RunQuestions;
use crate::use_cases::authenticate::is_in_use;
use crate::use_cases::run_asking::asker;
use crate::use_cases::run_orders::own_order;
use crate::use_cases::run_start::StartScene;
use crate::work::Work;

/// What a listening checkout says of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListenInput {
    /// The checkout.
    pub checkout: CheckoutToken,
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
    /// The agents its runs work with; `None` when it does not say.
    pub agents: Option<MachineAgents>,
    /// The pipelines its runs can follow; `None` when it does not say.
    pub pipelines: Option<MachinePipelines>,
    /// Those of them whose runs open no pull request.
    pub answer_only: AnswerOnly,
    /// Whether it shows and changes how its runs work when its member asks.
    pub shows_setup: bool,
    /// Whether it takes commands from its member's browser.
    pub takes_commands: bool,
    /// Whether it names the files of its trees when its member asks.
    pub names_files: bool,
    /// Whether it begins a run from elsewhere than its base, and does the rest that
    /// [`RunListener::begins_from`] names.
    pub begins_from: bool,
    /// Whether it ends when its member asks it to, and looks its machine over for them.
    pub ends_and_checks: bool,
    /// Whether it tells of the candidates that its machine checks, and checks and publishes them, when its
    /// member asks.
    pub keeps_candidates: bool,
    /// The version of its `yw`; `None` when it named none.
    pub version: Option<ProgramVersion>,
}

/// What a listening checkout is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListenerOrders {
    /// The orders that wait for it, the one placed first first.
    pub waiting: Vec<RunOrder>,
    /// The orders it took and has not said the end of, however long ago, in the same order.
    pub taken: Vec<RunOrder>,
    /// The member's runs that asked something and have not read the answer that is there.
    pub answered: BTreeSet<RunKey>,
    /// What is asked of the runs on its machine, the one asked first first.
    pub asks: Vec<RunAsk>,
    /// What is asked of how its runs work, the one asked first first.
    pub setup_asks: Vec<SetupAsk>,
}

/// Serves the checkouts of a member that listen.
pub struct RunListeners {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
    asks: Arc<RunAsks>,
    setup_asks: Arc<SetupAsks>,
}

impl RunListeners {
    /// Builds the use case. `asks` and `setup_asks` are those members place.
    pub fn new(deps: &Dependencies, asks: Arc<RunAsks>, setup_asks: Arc<SetupAsks>) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
            asks,
            setup_asks,
        }
    }

    /// Hears that a checkout of the caller listens, and tells it what is asked of it. A listener
    /// repeats itself every few seconds, so its word is written down only when it is news
    /// ([`RunListener::is_news`]) and nothing else waits for the store meanwhile. An order its `yw` is
    /// too old for goes on waiting, and is not told. What waits for a checkout that listens no more, and
    /// this one can do, is passed on to it ([`RunOrder::pass_on`]).
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Unauthorized`] when the caller is no
    /// longer a member; [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`] while the project takes no
    /// changes, whether there is news or not, so that an answer always means that it takes them;
    /// [`AppError::Store`] when the store fails.
    pub async fn listen(
        &self,
        actor: &Actor,
        input: ListenInput,
    ) -> Result<ListenerOrders, AppError> {
        actor.require_person()?;
        let (project, member) = (actor.project, actor.member);
        let now = self.clock.now();
        let said = RunListener {
            member,
            checkout: input.checkout,
            machine: input.machine,
            repository: input.repository,
            room: input.room,
            resting: input.resting,
            lacks: input.lacks,
            agents: input.agents,
            pipelines: input.pipelines,
            answer_only: input.answer_only,
            shows_setup: input.shows_setup,
            takes_commands: input.takes_commands,
            names_files: input.names_files,
            begins_from: input.begins_from,
            ends_and_checks: input.ends_and_checks,
            keeps_candidates: input.keeps_candidates,
            version: input.version,
            seen_at: now,
        };
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        work.require_here().await?;
        let kept = work.run_listeners_of(project, member).await?;
        if !kept.iter().any(|kept| kept.checkout == said.checkout) {
            self.say_that_it_ended(actor, &said.checkout, now);
        }
        let setup_asks = self
            .setup_asks
            .waiting_for(asker(actor), &said.checkout, now);
        let asks = self.asks.waiting_for(asker(actor), &said.checkout, now);
        let mut told = ListenerOrders {
            waiting: Vec::new(),
            taken: Vec::new(),
            answered: answered(&mut work, actor).await?,
            asks: still_meant(&mut work, actor, asks).await?,
            setup_asks: still_meant(&mut work, actor, setup_asks).await?,
        };
        let orders = work.run_orders_of(project, member).await?;
        let passes = !passed_on(&mut work, &kept, &orders, &said)
            .await?
            .is_empty();
        for order in orders {
            if order.listener != said.checkout {
                continue;
            }
            match &order.state {
                OrderState::Waiting if order.is_open(now) && said.can_do(&order.wanted) => {
                    told.waiting.push(order);
                }
                OrderState::Taken { .. } => told.taken.push(order),
                OrderState::Waiting | OrderState::Refused { .. } => {}
            }
        }
        drop(work);
        let kept = kept.iter().find(|kept| kept.checkout == said.checkout);
        let is_news = said.is_news(kept);
        if is_news || passes {
            let mut work = Work::begin_for(&*self.store, actor).await?;
            // Judged anew: another listener may have been given them, or the first may be back.
            let heard = work.run_listeners_of(project, member).await?;
            let orders = work.run_orders_of(project, member).await?;
            let passed = passed_on(&mut work, &heard, &orders, &said).await?;
            for order in &passed {
                work.save_run_order(project, order).await?;
            }
            if is_news {
                work.save_run_listener(project, &said).await?;
                let taken = FirstStep::shown_by_listener(&said);
                work.save_first_steps(project, member, &taken).await?;
            }
            work.commit_quietly().await?;
            told.waiting.extend(passed);
            told.waiting
                .sort_by_key(|order| (order.placed_at, order.id));
        }
        Ok(told)
    }

    /// Forgets that a checkout of the caller listens. Who asked it to end and got no answer is told that
    /// it did, so that the next one to listen there is not asked for it. Whatever else was asked stays.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Unauthorized`] when the caller is no
    /// longer a member; [`AppError::Store`] when the store fails.
    pub async fn leave(&self, actor: &Actor, checkout: &CheckoutToken) -> Result<(), AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        work.delete_run_listener(actor.project, actor.member, checkout)
            .await?;
        work.commit_despite_move().await?;
        self.say_that_it_ended(actor, checkout, self.clock.now());
        Ok(())
    }

    /// Answers who asked a checkout to end that it did. An ask can come in while the listener leaves, so
    /// the next one that begins there does this as well before it is told what waits for it.
    fn say_that_it_ended(&self, actor: &Actor, checkout: &CheckoutToken, now: OffsetDateTime) {
        let asker = asker(actor);
        for Asked { ask, .. } in self.setup_asks.waiting_for(asker, checkout, now) {
            if ask.want == SetupWant::End {
                self.setup_asks
                    .answer(asker, checkout, ask.id, SetupAnswer::Ends, now);
            }
        }
    }

    /// Gives an order to the checkout it was placed for, which begins `run` for it when it is a
    /// start. The same request made again goes through while an answer is still awaited, and is not
    /// weighed anew: the run at work on the item by then is its own. A start something stands in
    /// the way of now is kept refused, with that refusal as its reason. An order the checkout's `yw` is
    /// too old for goes on waiting.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an order there is not
    /// and for another member's; [`AppError::RunOrder`] when it is not this checkout's to take or
    /// no longer, when its `yw` is too old for the order, when `run` does not go with it, and for
    /// what stands in the way of a start; [`AppError::ItemClosed`] when its item closed;
    /// [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`] when the project takes no changes;
    /// [`AppError::Store`] when the store fails.
    pub async fn take(
        &self,
        actor: &Actor,
        id: RunOrderId,
        checkout: &CheckoutToken,
        run: Option<RunKey>,
    ) -> Result<(), AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let kept = own_order(&mut work, actor, id).await?;
        let mut order = kept.clone();
        order
            .take(checkout, run, now)
            .map_err(|refusal| RunOrderRefused::of(refusal, &kept))?;
        if order == kept {
            return Ok(());
        }
        if order.wanted.needs_begins_from() {
            let heard = work.run_listeners_of(actor.project, actor.member).await?;
            knows(&order, &heard)?;
        }
        let refused = match &order.wanted {
            Wanted::Start {
                item, seen, from, ..
            } => StartScene::read(&mut work, &self.hot_rules, actor.member, *item)
                .await?
                .refusal(seen, from.as_ref(), now),
            Wanted::Stop { .. }
            | Wanted::Resume { .. }
            | Wanted::BringInBase { .. }
            | Wanted::Publish { .. }
            | Wanted::Retarget { .. }
            | Wanted::GoOnFrom { .. } => None,
        };
        if let Some(refused) = &refused {
            let at = now;
            let why = reason(refused)?;
            order.state = OrderState::Refused { at, why };
        }
        work.save_run_order(actor.project, &order).await?;
        work.commit_quietly().await?;
        refused.map_or(Ok(()), Err)
    }

    /// Hears from a checkout how an order it was given went, however late: one that was carried out
    /// is deleted, since the run itself tells the rest, and one that was not is kept with the
    /// reason.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an order there is not
    /// and for another member's; [`AppError::RunOrder`] when it was placed for another checkout;
    /// [`AppError::Store`] when the store fails.
    pub async fn end(
        &self,
        actor: &Actor,
        id: RunOrderId,
        checkout: &CheckoutToken,
        refused: Option<RunReason>,
    ) -> Result<(), AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let kept = own_order(&mut work, actor, id).await?;
        let not_its_own = |refusal| RunOrderRefused::of(refusal, &kept);
        match refused {
            Some(why) => {
                let mut order = kept.clone();
                order.refuse(checkout, why, now).map_err(not_its_own)?;
                work.save_run_order(actor.project, &order).await?;
            }
            None => {
                kept.finish(checkout).map_err(not_its_own)?;
                work.delete_run_order(actor.project, id).await?;
            }
        }
        work.commit_despite_move().await
    }
}

/// That the checkout an order is for, as it was last `heard`, has a `yw` that can carry it out.
fn knows(order: &RunOrder, heard: &[RunListener]) -> Result<(), RunOrderRefused> {
    let its_own = heard.iter().find(|one| one.checkout == order.listener);
    match its_own {
        Some(its_own) if its_own.can_do(&order.wanted) => Ok(()),
        Some(its_own) => Err(RunOrderRefused::StartsUnsupported {
            host: its_own.machine.host.clone(),
        }),
        None => Err(RunOrderRefused::NobodyListens {
            host: Some(order.host.clone()),
        }),
    }
}

/// Those of a member's `orders` that go to the listener `to` instead of the one of `heard` they were
/// placed for, as they are then.
async fn passed_on(
    work: &mut Work,
    heard: &[RunListener],
    orders: &[RunOrder],
    to: &RunListener,
) -> Result<Vec<RunOrder>, AppError> {
    let project = work.project_id();
    let mut passed = Vec::new();
    for order in orders.iter().filter(|order| order.listener != to.checkout) {
        let Some(run) = order.wanted.run() else {
            continue;
        };
        let kept = work.reported_run(project, run).await?;
        let Some(on) = kept.and_then(|kept| kept.report.machine) else {
            continue;
        };
        let chosen = heard.iter().find(|one| one.checkout == order.listener);
        let mut order = order.clone();
        if order.pass_on(chosen, &on, to, to.seen_at) {
            passed.push(order);
        }
    }
    Ok(passed)
}

/// Those of `asked` whose member still has the token they asked with. A token is taken out of use
/// because somebody else may have it, and what they asked would still be done on the machine.
async fn still_meant<A>(
    work: &mut Work,
    actor: &Actor,
    asked: Vec<Asked<A>>,
) -> Result<Vec<A>, AppError> {
    let mut meant = Vec::new();
    for Asked { ask, token } in asked {
        if is_in_use(work, actor.member, &token).await? {
            meant.push(ask);
        }
    }
    Ok(meant)
}

/// The caller's runs whose question has an answer they have not read.
async fn answered(work: &mut Work, actor: &Actor) -> Result<BTreeSet<RunKey>, AppError> {
    let questions = RunQuestions::questions(work, actor.member).await?;
    questions
        .into_iter()
        .filter(|question| question.answer.is_some())
        .map(|question| RunKey::parse(&question.run).map_err(|error| unreadable(&error)))
        .collect()
}

/// The refusal as the reason the order keeps, in the words the machine is told.
fn reason(refused: &AppError) -> Result<RunReason, AppError> {
    RunReason::parse(&refused.to_string()).map_err(|error| unreadable(&error))
}

fn unreadable(error: &dyn std::error::Error) -> AppError {
    AppError::Store(StoreError::Corrupt {
        what: error.to_string(),
    })
}
