//! The orders written down here, and what is done with each: this listener asks for it, begins its
//! process, says how it went when that did not, and clears it away.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;
use std::process::Child;
use std::time::{Duration, SystemTime};

use yw_client::api::GivenRunOrder;
use yw_domain::ids::RunOrderId;
use yw_domain::session::CheckoutToken;
use yw_run::RunKey;

use super::super::super::journal::envelope::Unread;
use super::super::super::order::{Kept, OrderDir, Wanted, Word};
use super::super::decide::{OrderHere, RunHere, Stage, is_done};
use super::super::runs::{Runs, standing, written};
use super::Place;
use super::begin::{arguments, begins, wanted};
use crate::failure::Failure;

/// How long after it was begun the process of another listener's order may not be seen at its run.
/// From then on the run shows whether somebody is at it.
pub(super) const ON_ITS_WAY: Duration = Duration::from_secs(60);

/// The orders of the project on this machine.
#[derive(Debug)]
pub(super) struct Orders {
    place: Place,
    asking: BTreeSet<RunOrderId>,
    children: BTreeMap<RunOrderId, Child>,
}

impl Orders {
    /// The orders in `place`, none of which this listener has asked for or begun.
    pub fn new(place: Place) -> Self {
        Self {
            place,
            asking: BTreeSet::new(),
            children: BTreeMap::new(),
        }
    }

    /// How the server names the checkout.
    pub fn token(&self) -> &CheckoutToken {
        &self.place.token
    }

    /// The checkout.
    pub fn checkout(&self) -> &Path {
        &self.place.checkout
    }

    /// The orders of this checkout as they are now, and the runs that other listeners of the project
    /// had begun or go on a moment ago.
    pub fn look(&mut self) -> (BTreeMap<RunOrderId, OrderHere>, BTreeSet<RunKey>) {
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
        (orders, elsewhere)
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
    pub fn begin(&mut self, id: RunOrderId, wanted: &Wanted, runs: &Runs) {
        self.asking.remove(&id);
        let dir = self.dir(id);
        match self.begun(&dir, wanted, runs) {
            Ok(child) => {
                self.children.insert(id, child);
            }
            Err(why) => say(&dir, &Word::refused(why)),
        }
    }

    fn begun(&self, dir: &OrderDir, wanted: &Wanted, runs: &Runs) -> Result<Child, String> {
        let unready = |error: io::Error| {
            tracing::debug!(%error, "an order could not be prepared");
            "Its process could not be prepared on that machine.".to_owned()
        };
        let (from, gone) = match wanted {
            Wanted::Start { .. } => (
                self.place.checkout.clone(),
                "The checkout that machine listens in is not there any more.".to_owned(),
            ),
            Wanted::Stop { run }
            | Wanted::Resume { run }
            | Wanted::BringInBase { run }
            | Wanted::Publish { run }
            | Wanted::Retarget { run, .. }
            | Wanted::GoOnFrom { run, .. } => {
                let record = runs.journal(run).read().map_err(|unread| match unread {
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
        let mut command = runs.command(&from, output).map_err(unready)?;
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
    pub fn settle(&self, id: RunOrderId, runs: &Runs) {
        let dir = self.dir(id);
        // Kept until the word is said: a process that comes late finds it and does nothing.
        let Ok(Some(_hold)) = dir.hold() else {
            return;
        };
        let Some(kept) = dir.kept().filter(|_| dir.word().is_none()) else {
            return;
        };
        let run = kept.wanted.run();
        let mut journals = runs.all().into_iter();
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

    fn dir(&self, id: RunOrderId) -> OrderDir {
        OrderDir::of(&self.place.orders, id)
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

fn say(dir: &OrderDir, word: &Word) {
    if let Err(error) = dir.say(word) {
        // The next look finds the order without a word again.
        tracing::debug!(%error, "how an order went could not be written");
    }
}
