//! The processes a listener begins for runs that ask something: one puts the question on its item
//! when the run could not, and one has the run go on with the answer. Neither says how it went, so
//! that is read from the run.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus};
use std::time::{Duration, Instant};

use yw_run::RunKey;

use super::super::journal::record::Record;
use super::super::order::output_in;
use super::super::work::describe;
use super::decide::Standing;
use super::runs::{Runs, standing};
use crate::failure::sentence;

/// How long after a process did not do what it was for the next one is begun.
const AGAIN: Duration = Duration::from_secs(60);

/// What a process is begun for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Aim {
    /// The question is put on its item.
    Ask,
    /// The run goes on with the answer.
    Answer,
}

/// What became of a run that asked something.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum News {
    /// Its question is on its item.
    Asked,
    /// It goes on with the answer.
    GoesOn,
    /// It took the answer and is over, which ended as told.
    Over(String),
    /// What was to be done was not, and why.
    Failed(Aim, String),
    /// It took the answer and ended with it, but its item was not handed over to its person, and why.
    KeepsItem(String),
}

/// The processes begun for runs that ask something.
#[derive(Debug)]
pub(super) struct Attendants {
    /// Where what each prints is kept, by its run.
    dir: PathBuf,
    begun: BTreeMap<RunKey, Attendant>,
    tried: BTreeMap<RunKey, Tried>,
}

#[derive(Debug)]
struct Attendant {
    child: Child,
    aim: Aim,
    /// The turn of the question.
    turn: u32,
    /// Whether what became of the run was told.
    told: bool,
}

/// The last process that did not do what it was for.
#[derive(Debug)]
struct Tried {
    aim: Aim,
    turn: u32,
    at: Instant,
    /// Why, when that was told.
    why: Option<String>,
}

impl Attendants {
    /// Nobody yet; what those to come print is kept under `dir`.
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            begun: BTreeMap::new(),
            tried: BTreeMap::new(),
        }
    }

    /// The runs a process was begun for with this aim.
    pub fn of(&self, aim: Aim) -> BTreeSet<RunKey> {
        let begun = self.begun.iter().filter(|(_, begun)| begun.aim == aim);
        begun.map(|(run, _)| run.clone()).collect()
    }

    /// Whether a process was begun for the question `turn` of `run` and ended for nothing a moment
    /// ago.
    pub fn tried(&self, run: &RunKey, turn: u32) -> bool {
        let tried = self.tried.get(run);
        tried.is_some_and(|tried| tried.turn == turn && tried.at.elapsed() < AGAIN)
    }

    /// Begins a process for `run`. What there is to tell when none could be begun.
    pub fn begin(&mut self, run: &RunKey, aim: Aim, runs: &Runs) -> Option<News> {
        let record = runs.record(run)?;
        let turn = record.progress.run.asked();
        let begun = output_in(&self.dir.join(run.as_str()))
            .and_then(|output| runs.command(&record.checkout, output))
            .and_then(|mut command| command.args(["watch", run.as_str(), "--once"]).spawn());
        match begun {
            Ok(child) => {
                let attendant = Attendant {
                    child,
                    aim,
                    turn,
                    told: false,
                };
                self.begun.insert(run.clone(), attendant);
                None
            }
            Err(error) => {
                tracing::debug!(%error, %run, "no process could be begun for a run that asks");
                let why = if record.checkout.is_dir() {
                    "Its process could not be started."
                } else {
                    "The checkout it was started from is not there any more."
                };
                self.failed(run, aim, turn, why.to_owned(), Some(&record))
            }
        }
    }

    /// What became of the runs since this was last asked.
    pub fn news(&mut self, runs: &Runs) -> Vec<(RunKey, News)> {
        let mut news = Vec::new();
        for run in self.begun.keys().cloned().collect::<Vec<_>>() {
            // Asked before the run is read: what the process did it did before it ended.
            let ended = self
                .begun
                .get_mut(&run)
                .and_then(|begun| begun.child.try_wait().transpose());
            let now = runs.record(&run);
            let Some(begun) = self.begun.get_mut(&run) else {
                continue;
            };
            let (aim, turn) = (begun.aim, begun.turn);
            if !begun.told
                && let Some(became) = now.as_ref().and_then(|now| became(aim, turn, now))
            {
                begun.told = true;
                news.push((run.clone(), became));
            }
            let Some(ended) = ended else {
                continue;
            };
            let told = begun.told;
            self.begun.remove(&run);
            if told {
                continue;
            }
            // Without an answer, or with another process at the run, there is nothing to tell.
            if ended.is_ok_and(|status: ExitStatus| status.success()) {
                let tried = Tried {
                    aim,
                    turn,
                    at: Instant::now(),
                    why: None,
                };
                self.tried.insert(run, tried);
            } else {
                let why = last_words(&self.dir.join(run.as_str()));
                let failed = self.failed(&run, aim, turn, why, now.as_ref());
                news.extend(failed.map(|failed| (run, failed)));
            }
        }
        news
    }

    /// Leaves `run`, of which `now` is written, alone for a while. What there is to tell of it: nothing
    /// when the same was told of the same question before.
    fn failed(
        &mut self,
        run: &RunKey,
        aim: Aim,
        turn: u32,
        why: String,
        now: Option<&Record>,
    ) -> Option<News> {
        let tried = Tried {
            aim,
            turn,
            at: Instant::now(),
            why: Some(why.clone()),
        };
        let before = self.tried.insert(run.clone(), tried);
        let is_known = before.is_some_and(|before| {
            before.aim == aim && before.turn == turn && before.why.as_ref() == Some(&why)
        });
        (!is_known).then(|| not_done(aim, now, why))
    }
}

/// The failure a process printed whose output is kept in `dir`. It is told in the terminal the listener
/// runs in and nowhere else.
pub(super) fn last_words(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("output"))
        .ok()
        .and_then(|printed| {
            let mut said = printed.lines().filter_map(|line| line.strip_prefix("yw: "));
            said.next_back().map(sentence)
        })
        .unwrap_or_else(|| "Its process ended without saying why.".to_owned())
}

/// What became of a run a process was begun for at its question `turn`, by what is written of it
/// `now`; none while that shows nothing. Whether the item of a run that answered is handed over, or why
/// it is not, the end of the process shows.
fn became(aim: Aim, turn: u32, now: &Record) -> Option<News> {
    let is_same = now.progress.run.asked() == turn;
    match (aim, standing(Some(now))) {
        (Aim::Ask, Standing::Asks) if is_same => Some(News::Asked),
        (Aim::Ask, _) => None,
        (Aim::Answer, _) if now.hands_over() => None,
        (Aim::Answer, Standing::Over) => Some(News::Over(describe(now))),
        (Aim::Answer, Standing::Asks | Standing::Unasked) if is_same => None,
        (Aim::Answer, _) => Some(News::GoesOn),
    }
}

/// What there is to tell of a run, by what is written of it `now`, whose process did not do what it was
/// begun for, and `why`.
fn not_done(aim: Aim, now: Option<&Record>, why: String) -> News {
    if now.is_some_and(Record::hands_over) {
        News::KeepsItem(why)
    } else {
        News::Failed(aim, why)
    }
}

#[cfg(test)]
#[path = "attendants_tests.rs"]
mod tests;
