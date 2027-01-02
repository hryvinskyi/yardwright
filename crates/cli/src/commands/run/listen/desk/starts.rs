//! What a run can begin from here, looked for aside: GitHub and the remote are asked, and the listener has
//! others to answer meanwhile.

use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tokio::runtime::Builder;

use yw_domain::run::starts::{SoughtPull, Starts};

use super::super::super::journal::Journal;
use super::super::super::work::offered_here;
use super::super::equipment::Equipment;
use super::Desk;
use crate::commands::check::Governed;
use crate::context::Context;

/// How long somebody waits for an answer. What was found for one who does not any more is old.
const AWAITED_FOR: Duration = Duration::from_secs(60);

/// How many looks go on at once. Each asks GitHub several things.
const AT_ONCE: usize = 4;

impl Desk {
    /// What a run can begin from here, with the pull requests that `sought` finds; `None` until that is
    /// found, for whoever asks to ask again.
    pub(super) fn starts(&mut self, sought: Option<&SoughtPull>, ctx: &Context) -> Option<Starts> {
        let runs = &self.runs;
        self.starts.of(sought, Instant::now(), || {
            let (runs, ctx, sought) = (runs.clone(), ctx.clone(), sought.cloned());
            move || found(&ctx, runs.all(), sought.as_ref())
        })
    }
}

/// Looks what a run can begin from by the runs in `journals`; `None` when nothing could be asked at all.
fn found(ctx: &Context, journals: Vec<Journal>, sought: Option<&SoughtPull>) -> Option<Starts> {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .inspect_err(|error| tracing::debug!(%error, "what runs can begin from was not told"))
        .ok()?;
    let (lacks, governed) = runtime.block_on(async {
        let (lacks, _) = Equipment::of(ctx.cwd.clone()).look().await;
        // The settings that the listener was told when it began can have changed since.
        let connected = ctx.connect().await;
        let governed = connected.and_then(|connection| Governed::of(&connection, &connection.me));
        (lacks, governed)
    });
    let lack = lacks.first().copied();
    Some(offered_here(ctx, governed, lack, journals, sought))
}

/// The looks that nobody was told the result of yet.
#[derive(Debug, Default)]
pub(super) struct StartsLooks(Vec<Look>);

#[derive(Debug)]
struct Look {
    sought: Option<SoughtPull>,
    began: Instant,
    /// `None` once it ends when nothing could be found out.
    found: JoinHandle<Option<Starts>>,
}

impl StartsLooks {
    /// What was found of what is `sought`, told once. Before that, a look is begun aside unless one is under
    /// way for it `now`.
    fn of<L>(
        &mut self,
        sought: Option<&SoughtPull>,
        now: Instant,
        begin: impl FnOnce() -> L,
    ) -> Option<Starts>
    where
        L: FnOnce() -> Option<Starts> + Send + 'static,
    {
        let is_awaited = |look: &Look| now.saturating_duration_since(look.began) < AWAITED_FOR;
        self.0
            .retain(|look| is_awaited(look) || !look.found.is_finished());
        let of_it = |look: &Look| look.sought.as_ref() == sought;
        if let Some(at) = self.0.iter().position(of_it) {
            // One that nobody awaits may end right after the others were dropped: the next question drops it.
            let is_told = |look: &Look| is_awaited(look) && look.found.is_finished();
            let is_found = self.0.get(at).is_some_and(is_told);
            let look = is_found.then(|| self.0.swap_remove(at));
            return look.and_then(|look| look.found.join().ok().flatten());
        }
        if self.0.len() < AT_ONCE {
            self.0.push(Look {
                sought: sought.cloned(),
                began: now,
                found: thread::spawn(begin()),
            });
        }
        None
    }
}

#[cfg(test)]
#[path = "starts_tests.rs"]
mod tests;
