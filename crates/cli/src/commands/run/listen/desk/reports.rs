//! How the server hears of the runs that nobody is at: the listener tells of them in turn, and tells
//! again after a while what was not heard. Their pictures are sent beside that.

use std::collections::BTreeMap;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tokio::time::timeout;

use yw_domain::run::view::PictureDigest;
use yw_run::RunKey;

use super::super::super::journal::Journal;
use super::super::super::journal::record::Record;
use super::super::super::report::{LastWord, ReportedWork, is_unheard};
use super::super::super::work::{give_back_later, owes_it_back};
use super::super::runs::Runs;
use crate::context::Connection;

/// How long after the server was told of a run it is told again, when it has not heard all of it.
const TELLS_AGAIN: Duration = Duration::from_secs(60);

/// How long the pictures of a run are sent at a time, beside the listener's loop: they take longer than
/// the loop may wait.
const BESIDE: Duration = Duration::from_secs(60);

/// The longest pause between two turns of a run whose pictures do not get through.
const LONGEST_PAUSE: Duration = Duration::from_secs(60 * 60);

/// What the server has yet to hear or to get of a run that nobody is at.
#[derive(Debug)]
pub(super) struct Due {
    run: RunKey,
    /// Whether there is anything to hear, or a claim that the run is still to give back.
    is_unheard: bool,
    /// The pictures it waits for.
    pictures: Vec<PictureDigest>,
}

impl Due {
    /// None when the server has all there is of the run.
    pub fn of(journal: &Journal, record: &Record) -> Option<Self> {
        let due = Self {
            run: journal.key().clone(),
            is_unheard: is_unheard(journal, record) || owes_it_back(record),
            pictures: journal.wanted_pictures(),
        };
        (due.is_unheard || !due.pictures.is_empty()).then_some(due)
    }
}

/// The last time the pictures of a run were sent.
#[derive(Debug)]
struct Turn {
    begun: Instant,
    /// Those the server waited for.
    pictures: Vec<PictureDigest>,
    /// How long after it began they may have the next one.
    pause: Duration,
}

/// What this listener told the server of each run, and when.
#[derive(Debug, Default)]
pub(super) struct Reports {
    /// When the server was last told of a run.
    told: BTreeMap<RunKey, Instant>,
    /// When it was last sent the pictures of one.
    sent: BTreeMap<RunKey, Turn>,
    /// What sends the pictures of a run beside the loop. It is a thread of its own, which ends with
    /// the listener: nobody waits for it.
    beside: Option<JoinHandle<()>>,
}

impl Reports {
    /// Of the runs that are `due`, those that may have their turn `now`, the one that had it longest
    /// ago first. What there is to hear of a run waits for no pictures of another.
    pub fn in_turn(&self, mut due: Vec<Due>, now: Instant) -> Vec<RunKey> {
        let is_told = |due: &Due| due.is_unheard && self.is_time_to_tell(&due.run, now);
        due.retain(|due| is_told(due) || self.is_time_for(&due.pictures, &due.run, now));
        due.sort_by_key(|due| {
            if is_told(due) {
                self.told.get(&due.run).copied()
            } else {
                self.sent.get(&due.run).map(|turn| turn.begun)
            }
        });
        due.into_iter().map(|due| due.run).collect()
    }

    fn is_time_to_tell(&self, run: &RunKey, now: Instant) -> bool {
        let told = self.told.get(run);
        told.is_none_or(|told| now.saturating_duration_since(*told) >= TELLS_AGAIN)
    }

    /// Whether the `pictures` of `run`, when there are any, may be sent: when those of no other run are.
    /// Only the same ones wait for longer than a minute.
    fn is_time_for(&self, pictures: &[PictureDigest], run: &RunKey, now: Instant) -> bool {
        let is_over = |last: &Turn| {
            let is_same = last.pictures == pictures;
            let pause = if is_same { last.pause } else { TELLS_AGAIN };
            now.saturating_duration_since(last.begun) >= pause
        };
        !pictures.is_empty() && !self.is_busy_beside() && self.sent.get(run).is_none_or(is_over)
    }

    fn is_busy_beside(&self) -> bool {
        self.beside.as_ref().is_some_and(|last| !last.is_finished())
    }

    /// Tells the server where a run that nobody is at stands and what it did, for `patience` at most.
    /// When it is time for the pictures of the run, they are sent beside that, and this does not wait
    /// for them. A process that takes the run on meanwhile waits for the end of either.
    pub async fn send(
        &mut self,
        run: &RunKey,
        runs: &Runs,
        connection: &Connection,
        patience: Duration,
    ) {
        let journal = runs.journal(run);
        if !self.is_time_for(&journal.wanted_pictures(), run, Instant::now()) {
            self.told.insert(run.clone(), Instant::now());
            if journal.read().is_ok_and(|record| owes_it_back(&record)) {
                let returned = give_back_later(connection, &journal);
                if timeout(patience, returned).await.is_err() {
                    tracing::debug!(%run, "a claim is still to be given back");
                }
            }
            let Some(telling) = ReportedWork::to_tell(connection, &journal) else {
                return;
            };
            let telling = tokio::task::spawn_blocking(move || {
                telling.finish(LastWord::without_pictures(patience))
            });
            if let Err(error) = telling.await {
                tracing::debug!(%error, %run, "the telling of a run ended early");
            }
        }
        // The server may wait for some only since it heard of the run.
        let (pictures, now) = (journal.wanted_pictures(), Instant::now());
        if self.is_time_for(&pictures, run, now) {
            self.send_beside(run, pictures, now, || {
                let telling = ReportedWork::to_tell(connection, &journal)?;
                Some(move || {
                    telling.finish(LastWord::within(BESIDE));
                })
            });
        }
    }

    /// Has a thread do what `hold` gives for `run`: tell of it and send the `pictures` of it that the
    /// server waits for. As long as none of them gets through, the next turn is further off each time.
    fn send_beside<W: FnOnce() + Send + 'static>(
        &mut self,
        run: &RunKey,
        pictures: Vec<PictureDigest>,
        now: Instant,
        hold: impl FnOnce() -> Option<W>,
    ) {
        let stuck = self.sent.get(run).filter(|last| last.pictures == pictures);
        let pause = stuck.map_or(TELLS_AGAIN, |last| {
            last.pause.saturating_mul(2).min(LONGEST_PAUSE)
        });
        let turn = Turn {
            begun: now,
            pictures,
            pause,
        };
        self.sent.insert(run.clone(), turn);
        self.told.insert(run.clone(), now);
        let Some(telling) = hold() else {
            return;
        };
        let begun = thread::Builder::new()
            .name("yw-run-pictures".to_owned())
            .spawn(telling);
        self.beside = begun
            .inspect_err(|error| tracing::debug!(%error, %run, "the pictures of a run stay here"))
            .ok();
    }
}

#[cfg(test)]
#[path = "reports_tests.rs"]
mod tests;
