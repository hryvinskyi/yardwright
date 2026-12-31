//! What a listener finds on this machine and does to it: the orders written down here, the runs and
//! who is at them, and the processes it begins. Each process is one of a person's own commands.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use yw_client::api::GivenRunOrder;
use yw_client::private_file::Principal;
use yw_domain::ids::{ItemId, RunOrderId};
use yw_domain::session::CheckoutToken;
use yw_run::RunKey;

use super::super::order::{Wanted, Word, clear_old};
use super::super::setup::Lender;
use super::attendants::{Aim, Attendants, News};
use super::decide::{Here, RunHere, Stage, Standing};
use super::deletions::{DeletionNews, Deletions};
use super::openers::Openers;
use super::preparing::Preparing;
use super::runs::{Runs, standing, written};
use crate::context::{Connection, Context};
use crate::failure::Failure;
use crate::release;

mod asks;
mod begin;
mod candidates;
mod conflicts;
mod files;
mod orders;
mod pools;
mod project_runs;
mod reports;
mod said_once;
mod setups;
mod starts;
mod tidying;

use begin::begins;
use candidates::Begun;
use conflicts::Reckonings;
use orders::Orders;
use reports::{Due, Reports};
use said_once::SaidOnce;
pub(super) use setups::AtHand;
use starts::StartsLooks;
use tidying::Tidying;

/// Where a listener works.
#[derive(Debug)]
pub(super) struct Place {
    /// The checkout its runs begin from.
    pub checkout: PathBuf,
    /// How the server names it.
    pub token: CheckoutToken,
    /// The state directory of yw.
    pub state: PathBuf,
    /// The project's runs in it.
    pub runs: PathBuf,
    /// The project's orders in it.
    pub orders: PathBuf,
}

/// The listener's view of its machine.
#[derive(Debug)]
pub(super) struct Desk {
    runs: Runs,
    at_once: u32,
    orders: Orders,
    attendants: Attendants,
    openers: Openers,
    deletions: Deletions,
    reckonings: Reckonings,
    starts: StartsLooks,
    preparing: Preparing,
    /// Why the pool cannot be shown, as the terminal said it.
    pool_closed: SaidOnce,
    /// The same of what agents are given.
    tools_closed: SaidOnce,
    /// The runs that were over with nobody at them and nothing left to tell of them, which are not
    /// read again.
    over: BTreeSet<RunKey>,
    reports: Reports,
    tidying: Tidying,
    /// The processes of candidates.
    begun: Begun,
}

impl Desk {
    /// Clears away what is left of orders long ended, and looks after the ones there are.
    ///
    /// # Errors
    /// A [`Failure`] when the program cannot find its own file.
    pub fn new(place: Place, at_once: u32, ctx: &Context) -> Result<Self, Failure> {
        clear_old(&place.orders, SystemTime::now());
        let principal = Principal::from_env(&|name| ctx.var(name));
        // Found once: an update of yw replaces the file.
        let program = release::program_file()?;
        let runs = Runs::new(place.runs.clone(), principal, program);
        Ok(Self::at(place, runs, at_once))
    }

    fn at(place: Place, runs: Runs, at_once: u32) -> Self {
        let lender = Lender {
            checkout: place.checkout.clone(),
            state: place.state.clone(),
        };
        // The listeners of one project share the directory.
        let prepared = place.orders.join(format!("worktrees-{}", place.token));
        Self {
            attendants: Attendants::new(place.orders.clone()),
            openers: Openers::new(place.orders.clone()),
            deletions: Deletions::new(place.orders.clone()),
            reckonings: Reckonings::default(),
            starts: StartsLooks::default(),
            preparing: Preparing::new(lender, prepared),
            pool_closed: SaidOnce::default(),
            tools_closed: SaidOnce::default(),
            runs,
            at_once,
            orders: Orders::new(place),
            over: BTreeSet::new(),
            reports: Reports::default(),
            tidying: Tidying::default(),
            begun: Begun::default(),
        }
    }

    /// How the server names the checkout.
    pub fn token(&self) -> &CheckoutToken {
        self.orders.token()
    }

    /// The orders and the runs as they are now.
    pub fn look(&mut self) -> Here {
        self.begun.look();
        let (orders, elsewhere) = self.orders.look();
        let asking = self.attendants.of(Aim::Ask);
        let answering = self.attendants.of(Aim::Answer);
        let begun: BTreeSet<&RunKey> = orders
            .values()
            .filter(|here| here.stage == Stage::Carried)
            .filter_map(|here| begins(&here.wanted))
            .chain(&elsewhere)
            .chain(&asking)
            .chain(&answering)
            .collect();
        let mut runs = BTreeMap::new();
        let mut tried = BTreeSet::new();
        let mut due = Vec::new();
        for journal in self.runs.all() {
            let key = journal.key().clone();
            if self.over.contains(&key) {
                continue;
            }
            // To look who is at a run is to hold it for a moment, which would be in the way of a
            // process that is just about to take it on.
            let driven = !begun.contains(&key) && journal.driver().is_some();
            let record = written(&journal);
            let standing = standing(record.as_ref());
            if !driven && !begun.contains(&key) {
                if let Some(tells) = record.as_ref().and_then(|run| Due::of(&journal, run)) {
                    due.push(tells);
                } else if standing == Standing::Over {
                    self.over.insert(key);
                    continue;
                }
            }
            let turn = record.map(|record| record.progress.run.asked());
            if turn.is_some_and(|turn| self.attendants.tried(&key, turn)) {
                tried.insert(key.clone());
            }
            runs.insert(key, RunHere { standing, driven });
        }
        Here {
            at_once: self.at_once,
            orders,
            runs,
            elsewhere,
            asking,
            answering,
            tried,
            unheard: self.reports.in_turn(due, Instant::now()),
        }
    }

    /// Begins a process for a run that asks. What there is to tell when none could be begun.
    pub fn attend(&mut self, run: &RunKey, aim: Aim) -> Option<News> {
        self.attendants.begin(run, aim, &self.runs)
    }

    /// Tells the server where a run that nobody is at stands and what it did, for `patience` at most.
    pub async fn report(&mut self, run: &RunKey, connection: &Connection, patience: Duration) {
        self.reports
            .send(run, &self.runs, connection, patience)
            .await;
    }

    /// What became of the runs that asked since this was last asked.
    pub fn news(&mut self) -> Vec<(RunKey, News)> {
        self.attendants.news(&self.runs)
    }

    /// What became of the deletions members asked for since this was last asked.
    pub fn deletion_news(&mut self) -> Vec<(RunKey, DeletionNews)> {
        self.deletions.news(&self.runs)
    }

    /// The answers of `here`'s runs that a process began to go on with and did not come to: the
    /// server may list such a question no more.
    pub fn unfinished_answers(&self, here: &Here) -> Vec<RunKey> {
        let asks = here
            .runs
            .iter()
            .filter(|(_, run)| run.standing == Standing::Asks);
        asks.filter(|(run, _)| {
            let record = self.runs.record(run);
            record.is_some_and(|record| record.saved_answer().is_some())
        })
        .map(|(run, _)| run.clone())
        .collect()
    }

    /// Writes down that this listener asks for the order. What the server is to be asked.
    ///
    /// # Errors
    /// A [`Failure`] when it cannot be written: nothing may be asked for then.
    pub fn ask(&mut self, order: &GivenRunOrder) -> Result<Wanted, Failure> {
        self.orders.ask(order)
    }

    /// Begins the process of an order that was taken, or says why it has none.
    pub fn begin(&mut self, id: RunOrderId, wanted: &Wanted) {
        self.orders.begin(id, wanted, &self.runs);
    }

    /// Says of an order whose process ended without a word what its run shows.
    pub fn settle(&self, id: RunOrderId) {
        self.orders.settle(id, &self.runs);
    }

    /// The order as it is written down, and how it went.
    pub fn word(&self, id: RunOrderId) -> Option<(Wanted, Word)> {
        self.orders.word(id)
    }

    /// Clears an order away, unless it is another listener's by now.
    pub fn forget(&mut self, id: RunOrderId) {
        self.orders.forget(id);
    }

    /// The runs with a process at them that a listener's end leaves at work, by their items.
    pub fn at_work(&mut self) -> Vec<(RunKey, Option<ItemId>)> {
        let here = self.look();
        let driven = here.runs.iter().filter(|(_, run)| run.driven);
        let mut at_work: BTreeMap<RunKey, Option<ItemId>> = driven
            .map(|(run, _)| run)
            .chain(&here.answering)
            .map(|run| (run.clone(), self.item(run)))
            .collect();
        for order in here.orders.values() {
            if order.stage != Stage::Carried {
                continue;
            }
            match &order.wanted {
                Wanted::Start { run, item, .. } => {
                    at_work.insert(run.clone(), Some(*item));
                }
                Wanted::Resume { run }
                | Wanted::BringInBase { run }
                | Wanted::Publish { run }
                | Wanted::Retarget { run, .. }
                | Wanted::GoOnFrom { run, .. } => {
                    at_work.insert(run.clone(), self.item(run));
                }
                Wanted::Stop { .. } => {}
            }
        }
        at_work.into_iter().collect()
    }

    /// Deletes once a day what the programs printed of runs that were over long ago.
    pub fn tidy(&mut self) {
        self.tidying.look(&self.runs);
    }

    /// The item of a run that is written down here.
    pub fn item(&self, run: &RunKey) -> Option<ItemId> {
        self.runs.record(run).map(|record| record.item())
    }
}

#[cfg(test)]
#[path = "desk_tests.rs"]
mod tests;
