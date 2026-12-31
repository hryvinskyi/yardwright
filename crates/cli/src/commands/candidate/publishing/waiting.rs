//! The time between two looks at a publication.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use yw_candidate::Pauses;

use crate::commands::kept::Alone;

/// How often a person who asks to stop is heard.
const STEP: Duration = Duration::from_millis(100);

/// Waits on this machine. While it does, other candidates of the repository may be checked.
pub(super) struct Waiting<'a> {
    stop: &'a AtomicBool,
    only: &'a RefCell<Option<Alone>>,
    /// How long the version may take to work.
    time: Duration,
    /// When that is over; none before a request was accepted.
    ends: Cell<Option<Instant>>,
}

impl<'a> Waiting<'a> {
    /// Waits until `stop`, for a version that has this `time` to work. What is held in `only` is let go
    /// before each wait.
    pub(super) const fn new(
        stop: &'a AtomicBool,
        only: &'a RefCell<Option<Alone>>,
        time: Duration,
    ) -> Self {
        Self {
            stop,
            only,
            time,
            ends: Cell::new(None),
        }
    }
}

impl Pauses for Waiting<'_> {
    fn wait(&mut self, seconds: u64) {
        drop(self.only.take());
        let begun = Instant::now();
        let time = Duration::from_secs(seconds);
        // The last look is at the end of the time, not after it.
        let left = self
            .ends
            .get()
            .map(|ends| ends.saturating_duration_since(begun));
        let time = left
            .filter(|left| !left.is_zero())
            .map_or(time, |left| time.min(left));
        while !self.is_stopped() {
            let left = time.saturating_sub(begun.elapsed());
            if left.is_zero() {
                break;
            }
            thread::sleep(left.min(STEP));
        }
    }

    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// The time begins when this is asked for the first time, which is when the request was accepted.
    fn is_time_up(&self) -> bool {
        let now = Instant::now();
        let ends = self.ends.get().or_else(|| now.checked_add(self.time));
        self.ends.set(ends);
        ends.is_some_and(|ends| now >= ends)
    }
}

#[cfg(test)]
#[path = "waiting_tests.rs"]
mod tests;
