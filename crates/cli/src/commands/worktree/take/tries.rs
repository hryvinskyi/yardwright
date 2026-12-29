//! What a take remembers from one try to the next.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use yw_domain::worktree::WorktreeName;

use super::Ask;
use crate::commands::worktree::pool::Pool;
use crate::commands::worktree::project::Step;

/// The longest a take without a deadline waits for another yw to end: a preparation's time and a little
/// more.
const PATIENCE: Duration = Duration::from_secs(25 * 60);

/// Why one worktree handed over did not become ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NotReady {
    pub(super) reason: String,
    pub(super) then: Then,
}

/// What comes of a worktree that did not become ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Then {
    /// It is set aside until it is prepared again, and the take tries another.
    SetAside,
    /// The take tries another.
    TryAnother,
    /// It only waits to be prepared, which the take starts in the background once its hold is let go of,
    /// so that the preparation never finds it held.
    Prepare,
    /// The pool is not as it was when the take chose, and the take looks again what it has.
    LookAgain,
}

impl NotReady {
    /// The worktree failed for `reason`; `broken` sets it aside.
    pub(super) fn failed(reason: String, broken: bool) -> Self {
        let then = if broken {
            Then::SetAside
        } else {
            Then::TryAnother
        };
        Self { reason, then }
    }

    /// The worktree is not what the take chose any more, for `reason`.
    pub(super) fn changed(reason: String) -> Self {
        let then = Then::LookAgain;
        Self { reason, then }
    }

    /// The worktree is not prepared, and the take has no time to prepare it.
    pub(super) fn unprepared() -> Self {
        Self {
            reason: "it is not prepared yet, and a preparation does not fit in the time left"
                .to_owned(),
            then: Then::Prepare,
        }
    }
}

/// What a take has done so far, and how long it goes on.
pub(super) struct Tries {
    /// When the whole take must be over.
    pub(super) deadline: Option<Instant>,
    /// Until when it waits for a free worktree.
    pub(super) wait_until: Instant,
    pub(super) prepared_only: bool,
    /// The worktrees it was handed and gave back, oldest first.
    given_back: Vec<GivenBack>,
}

/// A worktree that a take was handed and gave back.
struct GivenBack {
    /// Where it is: a pool that moves has others of the same names.
    path: PathBuf,
    name: WorktreeName,
    /// Why it could not be made ready; none when only the pool had changed.
    failure: Option<String>,
}

impl Tries {
    /// None yet for `ask`, which begins now.
    pub(super) fn of(ask: &Ask, prepared_only: bool) -> Self {
        let started = Instant::now();
        let deadline = ask.deadline.map(|deadline| started + deadline);
        let mut wait_until = started + ask.wait;
        if let Some(deadline) = deadline {
            let room = deadline
                .checked_sub(Step::Reset.limit())
                .unwrap_or(started)
                .max(started);
            wait_until = wait_until.min(room);
        }
        Self {
            deadline,
            wait_until,
            prepared_only,
            given_back: Vec::new(),
        }
    }

    /// How long the take waits for another yw to end.
    pub(super) fn patience(&self) -> Duration {
        self.deadline.map_or(PATIENCE, |deadline| {
            deadline.saturating_duration_since(Instant::now())
        })
    }

    /// Whether the take has no time to prepare a worktree itself.
    pub(super) fn takes_only_prepared(&self) -> bool {
        self.prepared_only || self.deadline.is_some()
    }

    /// Notes that the worktree `name` of the `pool` was given back.
    pub(super) fn gave_back(&mut self, pool: &Pool, name: WorktreeName, not_ready: NotReady) {
        let failure = match not_ready.then {
            Then::SetAside | Then::TryAnother => Some(not_ready.reason),
            Then::Prepare | Then::LookAgain => None,
        };
        self.given_back.push(GivenBack {
            path: pool.path(&name),
            name,
            failure,
        });
    }

    /// Whether the worktree at `path` was given back.
    pub(super) fn is_given_back(&self, path: &Path) -> bool {
        self.given_back.iter().any(|given| given.path == path)
    }

    /// Whether the worktree at `path` could not be made ready.
    pub(super) fn failed(&self, path: &Path) -> bool {
        self.given_back
            .iter()
            .any(|given| given.path == path && given.failure.is_some())
    }

    /// Why worktrees of the `pool` did not become ready, when some did not.
    pub(super) fn failures_in(&self, pool: &Pool) -> Option<String> {
        let paths: Vec<PathBuf> = pool.names().iter().map(|name| pool.path(name)).collect();
        let failures: Vec<String> = self
            .given_back
            .iter()
            .filter(|given| paths.contains(&given.path))
            .filter_map(|given| {
                let failure = given.failure.as_ref()?;
                Some(format!("{}: {failure}", given.name))
            })
            .collect();
        (!failures.is_empty()).then(|| failures.join("; "))
    }
}
