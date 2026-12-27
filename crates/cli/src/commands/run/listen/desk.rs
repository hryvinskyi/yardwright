//! What a listener finds on this machine and does to it: the orders written down here, the runs and
//! who is at them, and the processes it begins. Each process is one of a person's own commands.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::PathBuf;
use std::process::Child;
use std::time::{Duration, Instant, SystemTime};

use yw_client::api::{GivenRunAsk, GivenRunOrder, RunOrderWork};
use yw_client::private_file::Principal;
use yw_domain::ids::{ItemId, RunOrderId};
use yw_domain::run::ask::{MachineAnswer, RunWant};
use yw_domain::run::output::{RunOutputs, WantedOutput};
use yw_domain::session::CheckoutToken;
use yw_run::RunKey;
use yw_run_local::Outputs;

use super::super::journal::Journal;
use super::super::journal::envelope::Unread;
use super::super::order::{Kept, OrderDir, Wanted, Word, clear_old};
use super::super::report::{ReportedWork, is_due};
use super::super::work::new_key;
use super::super::work::printed::delete_old;
use super::attendants::{Aim, Attendants, News};
use super::decide::{Here, OrderHere, RunHere, Stage, Standing, is_done};
use super::openers::{Openers, TreeAim, TreeNews};
use super::runs::{Runs, standing, written};
use crate::context::{Connection, Context};
use crate::failure::Failure;
use crate::release;

/// How long after it was begun the process of another listener's order may not be seen at its run.
/// From then on the run shows whether somebody is at it.
const ON_ITS_WAY: Duration = Duration::from_secs(60);

/// How long after the server was told of a run it is told again, when it has not heard all of it.
const TELLS_AGAIN: Duration = Duration::from_secs(60);

/// How long after the old outputs were looked for they are looked for again.
const TIDIES_AGAIN: Duration = Duration::from_secs(24 * 60 * 60);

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
    place: Place,
    runs: Runs,
    at_once: u32,
    asking: BTreeSet<RunOrderId>,
    children: BTreeMap<RunOrderId, Child>,
    attendants: Attendants,
    openers: Openers,
    /// The runs that were over with nobody at them and nothing left to tell of them, which are not
    /// read again.
    over: BTreeSet<RunKey>,
    /// When the server was last told of a run by this listener.
    told: BTreeMap<RunKey, Instant>,
    /// When the old outputs were looked for last.
    tidied: Option<Instant>,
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
        Self {
            attendants: Attendants::new(place.orders.clone()),
            openers: Openers::new(place.orders.clone()),
            place,
            runs,
            at_once,
            asking: BTreeSet::new(),
            children: BTreeMap::new(),
            over: BTreeSet::new(),
            told: BTreeMap::new(),
            tidied: None,
        }
    }

    /// How the server names the checkout.
    pub fn token(&self) -> &CheckoutToken {
        &self.place.token
    }

    /// The orders and the runs as they are now.
    pub fn look(&mut self) -> Here {
        // One that cannot be asked about is looked at as a stranger's: by the hold it has.
        self.children
            .retain(|_, child| matches!(child.try_wait(), Ok(None)));
        let mut orders = BTreeMap::new();
        let mut elsewhere = BTreeSet::new();
        for (id, dir) in OrderDir::all(&self.place.orders) {
            let Some(kept) = dir.kept() else {
                continue;
            };
            if self.is_own(&kept) {
                let stage = self.stage(id, &dir);
                let wanted = kept.wanted;
                orders.insert(id, OrderHere { wanted, stage });
            } else if is_on_its_way(&dir) {
                elsewhere.extend(begins(&kept.wanted).cloned());
            }
        }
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
        let mut unheard = BTreeSet::new();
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
                if record.as_ref().is_some_and(|run| is_due(&journal, run)) {
                    let told = self.told.get(&key);
                    if told.is_none_or(|told| told.elapsed() >= TELLS_AGAIN) {
                        unheard.insert(key.clone());
                    }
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
            unheard,
        }
    }

    fn stage(&self, id: RunOrderId, dir: &OrderDir) -> Stage {
        if dir.word().is_some() {
            Stage::Said
        } else if !dir.is_started() {
            if self.asking.contains(&id) {
                Stage::Asking
            } else {
                Stage::Left
            }
        } else if self.children.contains_key(&id) {
            Stage::Carried
        } else {
            match dir.hold() {
                Ok(Some(_)) => Stage::Unanswered,
                Ok(None) => Stage::Carried,
                Err(error) => {
                    tracing::debug!(%error, "it could not be seen who holds an order");
                    Stage::Carried
                }
            }
        }
    }

    /// Begins a process for a run that asks. What there is to tell when none could be begun.
    pub fn attend(&mut self, run: &RunKey, aim: Aim) -> Option<News> {
        self.attendants.begin(run, aim, &self.runs)
    }

    /// Tells the server where a run that nobody is at stands and what it did, for `patience` at most.
    /// A process that takes the run on meanwhile waits for the end of this.
    pub async fn report(&mut self, run: &RunKey, connection: &Connection, patience: Duration) {
        self.told.insert(run.clone(), Instant::now());
        let journal: Journal = self.runs.journal(run);
        let telling = match journal.settle() {
            Ok(Some(held)) => ReportedWork::new(connection, &journal, held),
            Ok(None) => return,
            Err(error) => {
                tracing::debug!(%error, %run, "a run could not be held to tell of it");
                return;
            }
        };
        let telling = tokio::task::spawn_blocking(move || telling.finish(patience));
        if let Err(error) = telling.await {
            tracing::debug!(%error, %run, "the telling of a run ended early");
        }
    }

    /// What became of the runs that asked since this was last asked.
    pub fn news(&mut self) -> Vec<(RunKey, News)> {
        self.attendants.news(&self.runs)
    }

    /// The answers of `here`'s runs that a process began to go on with and did not come to: the
    /// server may list such a question no more.
    pub fn unfinished_answers(&self, here: &Here) -> Vec<RunKey> {
        let asks = here
            .runs
            .iter()
            .filter(|(_, run)| run.standing == Standing::Asks);
        asks.filter(|(run, _)| {
            self.runs.record(run).is_some_and(|record| {
                let asked = record.progress.run.asked();
                record
                    .remote_answer
                    .is_some_and(|answer| answer.turn == asked)
            })
        })
        .map(|(run, _)| run.clone())
        .collect()
    }

    /// Writes down that this listener asks for the order, under the key it was asked for before when
    /// it was. What the server is to be asked.
    ///
    /// The server may give it an order that another checkout's listener asked for in vain: that one is
    /// this listener's from here on. One whose process was begun stays with whoever began it.
    ///
    /// # Errors
    /// A [`Failure`] when it cannot be written: nothing may be asked for then.
    pub fn ask(&mut self, order: &GivenRunOrder) -> Result<Wanted, Failure> {
        let dir = self.dir(order.id);
        let kept = dir.kept();
        let stays = kept
            .as_ref()
            .is_some_and(|kept| self.is_own(kept) || dir.is_started());
        let wanted = match kept {
            Some(kept) => kept.wanted,
            None => wanted(&order.work)?,
        };
        if !stays {
            let kept = Kept {
                listener: self.place.token.clone(),
                wanted: wanted.clone(),
            };
            dir.write(&kept).map_err(|error| {
                Failure::config(
                    "run_order_unwritable",
                    format!("The order could not be written down: {error}."),
                )
            })?;
        }
        self.asking.insert(order.id);
        Ok(wanted)
    }

    fn is_own(&self, kept: &Kept) -> bool {
        kept.listener == self.place.token
    }

    /// Begins the process of an order that was taken, or says why it has none.
    pub fn begin(&mut self, id: RunOrderId, wanted: &Wanted) {
        self.asking.remove(&id);
        let dir = self.dir(id);
        match self.begun(&dir, wanted) {
            Ok(child) => {
                self.children.insert(id, child);
            }
            Err(why) => say(&dir, &Word::refused(why)),
        }
    }

    fn begun(&self, dir: &OrderDir, wanted: &Wanted) -> Result<Child, String> {
        let unready = |error: io::Error| {
            tracing::debug!(%error, "an order could not be prepared");
            "Its process could not be prepared on that machine.".to_owned()
        };
        let (from, gone) = match wanted {
            Wanted::Start { .. } => (
                self.place.checkout.clone(),
                "The checkout that machine listens in is not there any more.".to_owned(),
            ),
            Wanted::Stop { run } | Wanted::Resume { run } | Wanted::BringInBase { run } => {
                let record = self
                    .runs
                    .journal(run)
                    .read()
                    .map_err(|unread| match unread {
                        Unread::Newer(newer) => newer.refusal().message,
                        Unread::Broken(error) => {
                            tracing::debug!(%error, %run, "a run could not be read");
                            format!("Run {run} cannot be read on that machine.")
                        }
                    })?;
                (
                    record.checkout,
                    format!("The checkout run {run} was started from is not there any more."),
                )
            }
        };
        if !from.is_dir() {
            return Err(gone);
        }
        let output = dir.output().map_err(unready)?;
        let mut command = self.runs.command(&from, output).map_err(unready)?;
        command.args(arguments(wanted));
        command.arg("--order").arg(dir.path());
        // From here on no process is begun for this order again, whatever happens to this one.
        dir.start().map_err(unready)?;
        command.spawn().map_err(|error| {
            tracing::debug!(%error, "a process of an order did not start");
            "Its process could not be started on that machine.".to_owned()
        })
    }

    /// Says of an order whose process ended without a word what its run shows. Nothing when a
    /// process has it after all.
    pub fn settle(&self, id: RunOrderId) {
        let dir = self.dir(id);
        // Kept until the word is said: a process that comes late finds it and does nothing.
        let Ok(Some(_hold)) = dir.hold() else {
            return;
        };
        let Some(kept) = dir.kept().filter(|_| dir.word().is_none()) else {
            return;
        };
        let run = kept.wanted.run();
        let mut journals = self.runs.all().into_iter();
        let journal = journals.find(|journal| journal.key() == run);
        let here = journal.map(|journal| RunHere {
            driven: journal.driver().is_some(),
            standing: standing(written(&journal).as_ref()),
        });
        let word = if is_done(&kept.wanted, here.as_ref()) {
            Word::Begun
        } else {
            Word::unexplained(&dir.output_from(&self.place.state))
        };
        say(&dir, &word);
    }

    /// The order as it is written down, and how it went.
    pub fn word(&self, id: RunOrderId) -> Option<(Wanted, Word)> {
        let dir = self.dir(id);
        Some((dir.kept()?.wanted, dir.word()?))
    }

    /// Clears an order away, unless it is another listener's by now. What its process printed stays
    /// when its word sends somebody there.
    pub fn forget(&mut self, id: RunOrderId) {
        self.asking.remove(&id);
        let dir = self.dir(id);
        if dir.kept().is_some_and(|kept| !self.is_own(&kept)) {
            return;
        }
        match dir.word() {
            Some(Word::Refused {
                in_output: true, ..
            }) => dir.keep_output(),
            Some(Word::Refused { .. } | Word::Begun) | None => dir.remove(),
        }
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
                Wanted::Resume { run } | Wanted::BringInBase { run } => {
                    at_work.insert(run.clone(), self.item(run));
                }
                Wanted::Stop { .. } => {}
            }
        }
        at_work.into_iter().collect()
    }

    /// What is asked of a run that is written down here. What takes longer is begun, and the answer is how
    /// it stands then; asked again meanwhile, it is not begun a second time. An output that cannot be
    /// read is told as one that is not there.
    ///
    /// # Errors
    /// The list of the run's outputs cannot be read.
    pub fn answer(
        &mut self,
        ask: &GivenRunAsk,
        here: &Here,
    ) -> io::Result<(MachineAnswer, Option<TreeNews>)> {
        let run = &ask.run;
        let news = match ask.want {
            RunWant::Outputs { part } => return Ok((self.outputs(run, part, here)?, None)),
            RunWant::Trees => None,
            RunWant::OpenTree => self.openers.begin(run, TreeAim::Open, &self.runs),
            RunWant::CloseTree => self.openers.begin(run, TreeAim::Close, &self.runs),
        };
        let trees = self.openers.trees(run, &self.runs);
        Ok((MachineAnswer::Trees { trees }, news))
    }

    fn outputs(
        &self,
        run: &RunKey,
        part: Option<WantedOutput>,
        here: &Here,
    ) -> io::Result<MachineAnswer> {
        let journal = self.runs.journal(run);
        let outputs = Outputs::of(&journal.records());
        let asked = part.map(|wanted| wanted.number);
        // Listed first: an output that is said to have ended is then read to its end.
        let told = outputs.told(
            |stage| journal.is_at_work(stage, here.is_driven(run)),
            asked,
        )?;
        let part = part.and_then(|wanted| {
            outputs.part(wanted).unwrap_or_else(|error| {
                tracing::debug!(%error, %run, "an output could not be read");
                None
            })
        });
        Ok(MachineAnswer::Outputs {
            outputs: RunOutputs::last_of(told, asked).map_err(io::Error::other)?,
            part,
        })
    }

    /// What became of the trees members asked for since this was last asked. One that nobody needs any
    /// more is removed meanwhile.
    pub fn tree_news(&mut self) -> Vec<(RunKey, TreeNews)> {
        let news = self.openers.news(&self.runs);
        self.openers.clear(&self.runs);
        news
    }

    /// Deletes once a day what the programs printed of runs that were over long ago.
    pub fn tidy(&mut self) {
        if self.tidied.is_some_and(|at| at.elapsed() < TIDIES_AGAIN) {
            return;
        }
        self.tidied = Some(Instant::now());
        for journal in self.runs.all() {
            if let Some(record) = written(&journal) {
                delete_old(&journal, &record);
            }
        }
    }

    /// The item of a run that is written down here.
    pub fn item(&self, run: &RunKey) -> Option<ItemId> {
        self.runs.record(run).map(|record| record.item())
    }

    fn dir(&self, id: RunOrderId) -> OrderDir {
        OrderDir::of(&self.place.orders, id)
    }
}

/// The run a process of the order works on; none when it only stops one.
fn begins(wanted: &Wanted) -> Option<&RunKey> {
    match wanted {
        Wanted::Start { run, .. } | Wanted::Resume { run } | Wanted::BringInBase { run } => {
            Some(run)
        }
        Wanted::Stop { .. } => None,
    }
}

/// Whether the process of another listener's order was begun a moment ago and has not said how it
/// went. Whether it lives is not asked: to ask is to hold its order, and it would give it up.
fn is_on_its_way(dir: &OrderDir) -> bool {
    let age = dir
        .started_at()
        .map(|at| SystemTime::now().duration_since(at));
    age.is_some_and(|age| age.is_ok_and(|age| age < ON_ITS_WAY)) && dir.word().is_none()
}

/// What an order wants, a run that is to begin named by a new key.
fn wanted(work: &RunOrderWork) -> Result<Wanted, Failure> {
    Ok(match work {
        RunOrderWork::Start {
            item,
            areas,
            seen,
            base,
            profile,
            run: _,
        } => Wanted::Start {
            item: *item,
            areas: areas.clone(),
            seen: seen.clone(),
            base: base.clone(),
            profile: profile.clone(),
            run: new_key()?,
        },
        RunOrderWork::Stop { run } => Wanted::Stop { run: run.clone() },
        RunOrderWork::Resume { run } => Wanted::Resume { run: run.clone() },
        RunOrderWork::BringInBase { run } => Wanted::BringInBase { run: run.clone() },
    })
}

/// The arguments of `yw run` that do what is wanted. Each value has been parsed into its own type,
/// and none of them can be read as an option.
fn arguments(wanted: &Wanted) -> Vec<String> {
    match wanted {
        Wanted::Start {
            item,
            areas,
            base,
            profile,
            ..
        } => std::iter::once(item.to_string())
            .chain(areas.iter().map(|area| format!("--area={area}")))
            .chain(base.iter().map(|base| format!("--base={base}")))
            .chain(profile.iter().map(|name| format!("--profile={name}")))
            .collect(),
        Wanted::Stop { run } => vec!["stop".to_owned(), run.to_string()],
        Wanted::Resume { run } => vec!["resume".to_owned(), run.to_string()],
        Wanted::BringInBase { run } => vec!["bring-in-base".to_owned(), run.to_string()],
    }
}

fn say(dir: &OrderDir, word: &Word) {
    if let Err(error) = dir.say(word) {
        // The next look finds the order without a word again.
        tracing::debug!(%error, "how an order went could not be written");
    }
}

#[cfg(test)]
#[path = "desk_tests.rs"]
mod tests;
