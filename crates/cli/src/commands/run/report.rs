//! Where a run stands, what it did and how its change looks, told to the server by the process at
//! its work: from a thread of its own, so that the run never waits for the server, and until the
//! server has the latest.

use std::io;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use yw_run_local::{Agents, Stage, StageResult};

use super::journal::Journal;
use super::journal::driving::Driving;
use super::work::cleaning::{CLEAN_UP_TIME, GIVE_UP_TIME};
use crate::context::Connection;

mod changes;
mod content;
mod pictures;
mod steps;
mod teller;

pub(super) use content::{is_due, is_unheard};
use teller::Teller;

/// How long whoever ends its work on a run waits for the server to hear the last of it.
#[derive(Debug, Clone, Copy)]
pub(super) struct LastWord {
    /// For the last report, the steps and the changes.
    word: Duration,
    /// In all, while the server still waits for pictures.
    pictures: Duration,
    /// Whether the person at the terminal is told that pictures are still sent.
    is_said: bool,
}

impl LastWord {
    /// At the end of a command a person began.
    pub(super) const USUAL: Self = Self {
        word: Duration::from_secs(10),
        pictures: Duration::from_secs(60),
        is_said: true,
    };

    /// At the end of a command for several runs: all but their pictures, which follow in a time of their
    /// own.
    pub(super) const WITHOUT_PICTURES: Self = Self::without_pictures(Self::USUAL.word);

    /// After that: the pictures of all those runs together.
    pub(super) const PICTURES: Self = Self {
        word: Duration::ZERO,
        ..Self::USUAL
    };

    /// `time` and no longer, whatever the server waits for, with nobody told.
    pub(super) const fn within(time: Duration) -> Self {
        Self {
            word: time,
            pictures: time,
            is_said: false,
        }
    }

    /// `time` and no longer, with no picture sent and nobody told.
    pub(super) const fn without_pictures(time: Duration) -> Self {
        Self {
            word: time,
            pictures: Duration::ZERO,
            is_said: false,
        }
    }

    /// How long that is for the run in `journal` as it stands now.
    pub(super) fn of(&self, journal: &Journal) -> Duration {
        if journal.wants_pictures() {
            self.pictures
        } else {
            self.word
        }
    }

    /// Gives each of `all` its turn with what those before it left of this, which `turn` answers, until
    /// nothing is left.
    pub(super) fn one_by_one<T>(mut self, all: Vec<T>, mut turn: impl FnMut(T, Self) -> Self) {
        for one in all {
            if self.is_over() {
                return;
            }
            self = turn(one, self);
        }
    }

    /// Whether no time is left.
    pub(super) const fn is_over(&self) -> bool {
        self.word.is_zero() && self.pictures.is_zero()
    }

    /// What is left of it after `time`.
    const fn after(self, time: Duration) -> Self {
        Self {
            word: self.word.saturating_sub(time),
            pictures: self.pictures.saturating_sub(time),
            is_said: self.is_said,
        }
    }
}

/// How long a process that only settles the run in `journal` may hold it: its last word, and some time
/// to tell the server how the pull request ended.
fn settling(journal: &Journal) -> Duration {
    LastWord::USUAL
        .of(journal)
        .saturating_add(Duration::from_secs(5))
}

/// How long a process at the work of the run in `journal` may go on once it was asked to stop: an agent
/// of it has some time to end, the project's commands clean up after its tree, the server hears its last
/// word, and some time goes by between them.
pub(super) fn stopping(journal: &Journal) -> Duration {
    Agents::GRACE
        .saturating_add(LastWord::USUAL.of(journal))
        .saturating_add(Duration::from_secs(20))
        .saturating_add(cleaning_up(journal))
}

/// Whether the run in `journal` cleans up after its tree now, as far as the process at its work wrote down.
pub(super) fn is_cleaning_up(journal: &Journal) -> bool {
    !cleaning_up(journal).is_zero()
}

/// How long that may still go on: the project's commands, and the programs that take back what they lent.
fn cleaning_up(journal: &Journal) -> Duration {
    let Ok(record) = journal.read() else {
        return Duration::ZERO;
    };
    let is_at_it = record
        .stages
        .last()
        .is_some_and(|last| last.stage == Stage::Cleanup && last.result == StageResult::Running);
    let Some(policy) = record.policy.as_ref().filter(|_| is_at_it) else {
        return Duration::ZERO;
    };
    let settings = &policy.settings;
    let parts = [
        (settings.clean_up.is_empty(), CLEAN_UP_TIME),
        (settings.executors.is_empty(), GIVE_UP_TIME),
    ];
    let parts = parts.into_iter().filter(|(is_nothing, _)| !is_nothing);
    parts
        .map(|(_, time)| time.saturating_add(Agents::GRACE))
        .sum()
}

/// The hold [`Journal::settle`] gives: another process that only settles the run is waited for.
///
/// # Errors
/// When the hold's file cannot be opened or written.
pub(super) async fn settle_in_turn(journal: &Journal) -> io::Result<Option<Driving>> {
    let settle = async |patience| journal.settle_within(patience).await;
    in_turn(journal, || settling(journal), settle).await
}

/// The hold that `take` gives when it waits for as long as another process may have the run, which
/// `held_for` says: that grows when the holder hears that the server waits for pictures.
async fn in_turn(
    journal: &Journal,
    held_for: impl Fn() -> Duration,
    take: impl AsyncFn(Duration) -> io::Result<Option<Driving>>,
) -> io::Result<Option<Driving>> {
    let from = Instant::now();
    loop {
        let driving = take(held_for().saturating_sub(from.elapsed())).await?;
        if driving.is_some() || journal.driver().is_some() || from.elapsed() >= held_for() {
            return Ok(driving);
        }
    }
}

/// The hold on a run's work, during which the server is told where the run stands. The last report
/// is sent before the run is free for another process, which numbers its own after it.
pub(super) struct ReportedWork {
    // Dropped in this order.
    teller: Option<Teller>,
    _driving: Driving,
}

impl ReportedWork {
    /// Tells the server of the run while `driving` is held. A run whose reports cannot be sent at
    /// all goes on without them.
    pub(super) fn new(connection: &Connection, journal: &Journal, driving: Driving) -> Self {
        journal.note_telling();
        let teller = Teller::start(connection, journal)
            .inspect_err(|error| tracing::debug!(error = %error, "the run is not reported"))
            .ok();
        Self {
            teller,
            _driving: driving,
        }
    }

    /// The telling of a run that nobody else holds.
    pub(super) fn to_tell(connection: &Connection, journal: &Journal) -> Option<Self> {
        let held = journal.settle().unwrap_or_else(|error| {
            tracing::debug!(%error, run = %journal.key(), "a run could not be held to tell of it");
            None
        })?;
        Some(Self::new(connection, journal, held))
    }

    /// The hold for this process, as [`Journal::drive`] gives it.
    ///
    /// # Errors
    /// When the hold's file cannot be opened or written.
    pub(super) fn take(connection: &Connection, journal: &Journal) -> io::Result<Option<Self>> {
        Ok(journal
            .drive()?
            .map(|driving| Self::new(connection, journal, driving)))
    }

    /// The hold for this process, as [`Journal::drive_within`] gives it: another process that only
    /// tells the server of the run is waited for.
    ///
    /// # Errors
    /// When the hold's file cannot be opened or written.
    pub(super) async fn take_in_turn(
        connection: &Connection,
        journal: &Journal,
    ) -> io::Result<Option<Self>> {
        let drive = async |patience| journal.drive_within(patience).await;
        let driving = in_turn(journal, || settling(journal), drive).await?;
        Ok(driving.map(|driving| Self::new(connection, journal, driving)))
    }

    /// Has the work that heeds `stop` end once the server takes nothing of the run any more because of its
    /// project.
    pub(super) fn stops_by(&self, stop: &Arc<AtomicBool>) {
        if let Some(teller) = &self.teller {
            teller.stops_by(stop);
        }
    }

    /// Frees the run once the server heard the last of it, or `patience` is over. What is left of
    /// that for other runs: none when the server takes no reports from here.
    pub(super) fn finish(mut self, patience: LastWord) -> LastWord {
        self.teller
            .take()
            .map_or(patience, |mut teller| teller.finish(patience))
    }
}

#[cfg(test)]
#[path = "report_tests.rs"]
pub(super) mod tests;
