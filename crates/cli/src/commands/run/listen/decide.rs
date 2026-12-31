//! What a listener does next, decided from what the server says and what this machine knows. Nothing
//! here reads a file, starts a process or asks the server.
//!
//! An order begins one process at most. It is asked of the server under a key written down first, it
//! is marked before its process starts, and an order that is marked, or that the server says was
//! taken by a listener that ended, never begins one here. Whoever asked is told of the doubt and can
//! ask again; a run begun twice cannot be taken back.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use yw_client::api::{GivenRunOrder, RunOrderWork, RunOrdersGiven};
use yw_domain::ids::RunOrderId;
use yw_domain::run::listener::RestingRuns;
use yw_run::{Run, RunKey, State};

use super::super::order::Wanted;

/// What this machine knows of the orders and the runs of the project.
#[derive(Debug, Default)]
pub(super) struct Here {
    /// How many runs may be at work at once.
    pub at_once: u32,
    /// The orders of this checkout that are written down here.
    pub orders: BTreeMap<RunOrderId, OrderHere>,
    /// The runs that are written down here.
    pub runs: BTreeMap<RunKey, RunHere>,
    /// The runs other listeners of the project had begun or go on a moment ago. Nobody is seen at
    /// their work yet.
    pub elsewhere: BTreeSet<RunKey>,
    /// The runs a process puts the question of on its item.
    pub asking: BTreeSet<RunKey>,
    /// The runs a process has go on with their answer.
    pub answering: BTreeSet<RunKey>,
    /// The runs such a process ended for a moment ago, and which wait to be tried again.
    pub tried: BTreeSet<RunKey>,
    /// The runs nobody is at that the server is told of now, in the order in which they have their turn.
    pub unheard: Vec<RunKey>,
}

/// An order as it is written down here.
#[derive(Debug)]
pub(super) struct OrderHere {
    /// What is to be done.
    pub wanted: Wanted,
    /// How far it is.
    pub stage: Stage,
}

/// How far an order is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    /// This listener asks the server for it and has no answer yet.
    Asking,
    /// A listener that ended wrote it down and began nothing.
    Left,
    /// A process is at it, or on its way to it.
    Carried,
    /// Its process ended without saying how it went.
    Unanswered,
    /// Its process said how it went.
    Said,
}

/// A run as it is written down here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RunHere {
    /// How it stands.
    pub standing: Standing,
    /// Whether a process is at its work.
    pub driven: bool,
}

/// How a run stands, as far as a listener cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::commands::run) enum Standing {
    /// It goes on as long as a process does its work.
    Works,
    /// It waits for a person to settle something and to have it go on.
    HeldUp,
    /// It waits for an answer to its question.
    Asks,
    /// It has a question that is not on its item yet, so nobody can answer it.
    Unasked,
    /// Its pull request waits for a person.
    Waits,
    /// It is over.
    Over,
    /// What is written of it cannot be read, or is for a newer yw to read.
    Unreadable,
}

impl Standing {
    /// How `run` stands. Whether its question is on its item, the run itself does not know.
    pub(in crate::commands::run) fn of(run: &Run) -> Self {
        match run.state() {
            State::Preparing
            | State::Implementing(_)
            | State::Checking
            | State::Reviewing
            | State::Publishing
            | State::Rechecking
            | State::LookingOver
            | State::WaitingForCi(_) => {
                if run.held_up().is_some() {
                    Self::HeldUp
                } else {
                    Self::Works
                }
            }
            State::WaitingForAnswer(_) => Self::Asks,
            State::WaitingForPerson(_) => Self::Waits,
            State::Merged(_)
            | State::Rejected(_)
            | State::Answered
            | State::Failed(_)
            | State::Stopped => Self::Over,
        }
    }

    /// Whether an order to stop the run was carried out.
    pub(in crate::commands::run) const fn is_stopped(self) -> bool {
        match self {
            Self::Waits | Self::Over => true,
            Self::Works | Self::HeldUp | Self::Asks | Self::Unasked | Self::Unreadable => false,
        }
    }
}

/// Whether a process that ended without a word did what was wanted, as far as its run shows it.
/// `run` is none when nothing is written of it here.
pub(super) fn is_done(wanted: &Wanted, run: Option<&RunHere>) -> bool {
    let Some(run) = run else {
        return false;
    };
    match wanted {
        Wanted::Start { .. } => true,
        Wanted::Stop { .. } => run.standing.is_stopped(),
        Wanted::Resume { .. } => match run.standing {
            Standing::Works | Standing::HeldUp | Standing::Unreadable => run.driven,
            Standing::Asks | Standing::Unasked | Standing::Waits | Standing::Over => true,
        },
        // It waited for its person before as well, so that shows nothing of what was asked for.
        Wanted::BringInBase { .. }
        | Wanted::Publish { .. }
        | Wanted::Retarget { .. }
        | Wanted::GoOnFrom { .. } => match run.standing {
            Standing::Works | Standing::HeldUp | Standing::Unreadable | Standing::Waits => {
                run.driven
            }
            Standing::Asks | Standing::Unasked | Standing::Over => true,
        },
    }
}

/// How old an answer to the taking of an order may be.
const FRESH: Duration = Duration::from_secs(60);

/// Whether a process may begin on the word that its order was taken. The times are those of the
/// clock on the wall, as the other one may stand still while the machine sleeps: a machine that
/// slept in between may have been given up, and the member may have begun the run elsewhere.
pub(super) fn is_fresh(asked_at: SystemTime, now: SystemTime) -> bool {
    now.duration_since(asked_at).is_ok_and(|age| age <= FRESH)
}

/// One thing for the listener to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Step {
    /// Tell the server what the order's process said, and clear the order away.
    Tell(RunOrderId),
    /// Say of an order whose process ended without a word what can be said.
    Settle(RunOrderId),
    /// Tell the server that the order was taken and nothing was begun for it.
    Disown(RunOrderId),
    /// Clear away what is written of an order the server no longer has.
    Forget(RunOrderId),
    /// Take the order and begin its process.
    CarryOut(Box<GivenRunOrder>),
    /// Put the run's question on its item.
    Ask(RunKey),
    /// Have the run go on with its answer.
    Answer(RunKey),
    /// Tell the server where the run stands and what it did.
    Report(RunKey),
}

impl Here {
    /// How many more runs may begin.
    pub fn room(&self) -> u32 {
        self.left(&self.occupied())
    }

    /// The runs that should be at work and that nobody is at.
    pub fn resting(&self) -> RestingRuns {
        let ordered: BTreeSet<_> = self.orders.values().map(|here| here.wanted.run()).collect();
        let resting = self
            .runs
            .iter()
            .filter(|(run, here)| {
                here.standing == Standing::Works
                    && !here.driven
                    && !self.answering.contains(*run)
                    && !self.elsewhere.contains(*run)
                    && !ordered.contains(run)
            })
            .map(|(run, _)| run.clone())
            .filter(RunKey::is_made)
            .take(RestingRuns::MAX)
            .collect();
        RestingRuns::new(resting).unwrap_or_default()
    }

    /// Whether a process is at the run, or on its way to it.
    pub fn is_driven(&self, run: &RunKey) -> bool {
        let is_carried =
            |order: &OrderHere| order.stage == Stage::Carried && order.wanted.run() == run;
        self.runs.get(run).is_some_and(|here| here.driven)
            || [&self.elsewhere, &self.asking, &self.answering]
                .iter()
                .any(|runs| runs.contains(run))
            || self.orders.values().any(is_carried)
    }

    /// The orders whose processes said how they went.
    pub fn said(&self) -> Vec<RunOrderId> {
        let said = self
            .orders
            .iter()
            .filter(|(_, here)| here.stage == Stage::Said);
        said.map(|(id, _)| *id).collect()
    }

    /// What to do now that the server gives these orders, in this order.
    pub fn next(&self, given: &RunOrdersGiven) -> Vec<Step> {
        let mut steps = self.settling(given);
        let orders = self.open(given);
        let (stops, others): (Vec<_>, Vec<_>) = orders
            .into_iter()
            .partition(|order| matches!(order.work, RunOrderWork::Stop { .. }));
        steps.extend(stops.into_iter().cloned().map(carry_out));
        // To ask takes a moment and no work, so a full machine does it too.
        steps.extend(self.unasked(given).map(Step::Ask));

        let mut occupied = self.occupied();
        for run in self.answered(given) {
            if self.left(&occupied) > 0 {
                occupied.insert(Place::Run(run));
                steps.push(Step::Answer(run.clone()));
            }
        }
        for order in others {
            let place = match self.orders.get(&order.id) {
                Some(here) => Place::Run(here.wanted.run()),
                None => Place::Order(order.id),
            };
            // An order whose taking the server did not answer has its place already.
            if occupied.contains(&place) {
                steps.push(carry_out(order.clone()));
            } else if self.left(&occupied) > 0 {
                occupied.insert(place);
                steps.push(carry_out(order.clone()));
            }
        }
        // One at a time and last: it may take a while, and what was asked does not wait for it.
        steps.extend(self.untold(given).map(Step::Report).next());
        steps
    }

    /// The steps that begin nothing: they answer for what was begun and clear away what was not.
    fn settling(&self, given: &RunOrdersGiven) -> Vec<Step> {
        let is_in = |orders: &[GivenRunOrder], id| orders.iter().any(|order| order.id == id);
        let written = self.orders.iter().filter_map(|(id, here)| {
            let id = *id;
            let taken = is_in(&given.taken, id);
            match here.stage {
                Stage::Said => Some(Step::Tell(id)),
                Stage::Unanswered => Some(Step::Settle(id)),
                Stage::Carried => None,
                Stage::Left if taken => Some(Step::Disown(id)),
                Stage::Asking if taken => None,
                Stage::Left | Stage::Asking => {
                    (!is_in(&given.waiting, id)).then_some(Step::Forget(id))
                }
            }
        });
        let unwritten = given
            .taken
            .iter()
            .filter(|order| !self.orders.contains_key(&order.id))
            .map(|order| Step::Disown(order.id));
        written.chain(unwritten).collect()
    }

    /// The orders a process may be begun for, the oldest first.
    fn open<'g>(&self, given: &'g RunOrdersGiven) -> Vec<&'g GivenRunOrder> {
        let stage = |order: &GivenRunOrder| self.orders.get(&order.id).map(|here| here.stage);
        let asked = given
            .taken
            .iter()
            .filter(|order| stage(order) == Some(Stage::Asking));
        let waiting = given
            .waiting
            .iter()
            .filter(|order| matches!(stage(order), None | Some(Stage::Left | Stage::Asking)));
        asked.chain(waiting).collect()
    }

    /// The runs whose question nobody puts on its item yet.
    fn unasked(&self, given: &RunOrdersGiven) -> impl Iterator<Item = RunKey> {
        let left = self.left_alone(given);
        let unasked = self.runs.iter().filter(move |(run, here)| {
            here.standing == Standing::Unasked && !here.driven && !left.contains(*run)
        });
        unasked.map(|(run, _)| run.clone())
    }

    /// The runs whose answer nobody takes yet.
    fn answered<'g>(&self, given: &'g RunOrdersGiven) -> impl Iterator<Item = &'g RunKey> {
        let left = self.left_alone(given);
        given.answered.iter().filter(move |run| {
            let here = self.runs.get(*run);
            here.is_some_and(|here| here.standing == Standing::Asks && !here.driven)
                && !left.contains(*run)
        })
    }

    /// The runs to tell the server of. A process about to go on with one tells of it itself, and must
    /// not find it held.
    fn untold(&self, given: &RunOrdersGiven) -> impl Iterator<Item = RunKey> {
        let left = self.left_alone(given);
        let is_at_rest = |run: &RunKey| {
            let here = self.runs.get(run);
            here.is_some_and(|here| here.standing != Standing::Unasked && !here.driven)
        };
        let untold = self.unheard.iter().filter(move |run| {
            is_at_rest(run) && !left.contains(*run) && !given.answered.contains(*run)
        });
        untold.cloned()
    }

    /// The runs no process is begun for now though they ask something: one is at them already or was
    /// a moment ago, or an order is about them, which goes first.
    fn left_alone(&self, given: &RunOrdersGiven) -> BTreeSet<RunKey> {
        self.orders
            .values()
            .map(|here| here.wanted.run().clone())
            .chain(given.waiting.iter().chain(&given.taken).filter_map(about))
            .chain(self.elsewhere.iter().cloned())
            .chain(self.asking.iter().cloned())
            .chain(self.answering.iter().cloned())
            .chain(self.tried.iter().cloned())
            .collect()
    }

    /// The places taken: each run a process is at, and each a process is on its way to.
    fn occupied(&self) -> BTreeSet<Place<'_>> {
        let driven = self.runs.iter().filter(|(_, here)| here.driven);
        let ordered = self.orders.values().filter(|here| {
            let begins = match here.wanted {
                Wanted::Start { .. }
                | Wanted::Resume { .. }
                | Wanted::BringInBase { .. }
                | Wanted::Publish { .. }
                | Wanted::Retarget { .. }
                | Wanted::GoOnFrom { .. } => true,
                Wanted::Stop { .. } => false,
            };
            begins && matches!(here.stage, Stage::Asking | Stage::Carried)
        });
        driven
            .map(|(run, _)| run)
            .chain(ordered.map(|here| here.wanted.run()))
            .chain(&self.answering)
            .chain(&self.elsewhere)
            .map(Place::Run)
            .collect()
    }

    fn left(&self, occupied: &BTreeSet<Place<'_>>) -> u32 {
        let occupied = u32::try_from(occupied.len()).unwrap_or(u32::MAX);
        self.at_once.saturating_sub(occupied)
    }
}

/// What takes a place among the runs at work.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Place<'a> {
    Run(&'a RunKey),
    /// An order whose run has no key yet.
    Order(RunOrderId),
}

fn carry_out(order: GivenRunOrder) -> Step {
    Step::CarryOut(Box::new(order))
}

/// The run an order names.
fn about(order: &GivenRunOrder) -> Option<RunKey> {
    match &order.work {
        RunOrderWork::Start { run, .. } => run.clone(),
        RunOrderWork::Stop { run }
        | RunOrderWork::Resume { run }
        | RunOrderWork::BringInBase { run }
        | RunOrderWork::Publish { run }
        | RunOrderWork::Retarget { run, .. }
        | RunOrderWork::GoOnFrom { run, .. } => Some(run.clone()),
    }
}

#[cfg(test)]
#[path = "decide_tests.rs"]
mod tests;
