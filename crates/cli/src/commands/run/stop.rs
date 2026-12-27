//! Stopping runs: asking the process at a run's work to end it, ending a run that has none, and
//! hearing the signals that ask it of this process.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use yw_run::{RunKey, State, Step};

use super::super::journal::Journal;
use super::super::journal::driving::Driving;
use super::super::journal::envelope::NewerRun;
use super::super::report::{ReportedWork, stopping};
use super::end_here;
use super::refusals::driven;
use super::saved::{lock_run, principal, read};
use super::telling::{at_rest, line, newer_line};
use crate::context::Context;
use crate::failure::{Failure, sentence};

/// Stops a run: the process at its work is asked to end it, or, with none at it, it is ended here.
/// A run that a newer yw wrote down is ended by its process alone.
///
/// # Errors
/// A [`Failure`] when the server cannot be reached, the run does not exist, its process cannot be
/// asked, or it has none and a newer yw wrote it down.
pub(in crate::commands::run) async fn stop(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let _driving = match journal.driver() {
        None => match journal.newer() {
            Some(newer) => return Err(newer.refusal()),
            None => lock_run(&connection, &journal, key).await?,
        },
        Some(process) => match ask_to_stop(key, &journal, process).await? {
            Asked::AtWork => return Ok(()),
            Asked::LeftNewer(newer) => {
                println!("{}", newer_line(&newer));
                return Ok(());
            }
            Asked::Left(driving) => {
                let record = read(&journal, key)?;
                if !matches!(record.progress.run.state(), State::WaitingForAnswer(_)) {
                    println!("{}", line(&record));
                    return Ok(());
                }
                // The process only watched for an answer, and leaves the run as it found it.
                ReportedWork::new(&connection, &journal, driving)
            }
        },
    };
    let mut record = read(&journal, key)?;
    let state = record.progress.run.state().clone();
    if record.publication.is_some() && !matches!(state, State::WaitingForCi(_)) {
        return Err(Failure::refused(
            "publication_already_started",
            "Publication may already have reached the forge. Resume the run to reconcile it.",
        ));
    }
    if !state.is_open() && record.told && !record.cleanup_pending {
        println!("{}: there is nothing to stop.", at_rest(&record));
        return Ok(());
    }
    // The item of a run that answered would stay with a run nobody works on: what is missing of its
    // handing over is done here.
    let hands_over = record.hands_over();
    if !hands_over {
        journal.note("stopped with no process at its work");
    }
    end_here(&connection, &journal, &mut record, Step::Stopped, ctx).await?;
    if hands_over {
        println!(
            "Run {key} has answered, so it has no work to stop. Its item is handed over to you."
        );
    }
    println!("{}", line(&record));
    Ok(())
}

/// What came of asking the process at a run's work to stop it.
enum Asked {
    /// It still holds the run.
    AtWork,
    /// It left the run, which this process holds now.
    Left(Driving),
    /// It left a run that a newer yw wrote down, which nobody holds.
    LeftNewer(NewerRun),
}

/// Asks `process`, at the run's work, to stop it, and waits for it to.
async fn ask_to_stop(key: &RunKey, journal: &Journal, process: u32) -> Result<Asked, Failure> {
    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;
    let pid = i32::try_from(process).map_err(|_| driven(key, Some(process)))?;
    kill(Pid::from_raw(pid), Signal::SIGTERM).map_err(|error| {
        Failure::config(
            "unstoppable_run",
            sentence(&format!(
                "process {process} at the work of run {key} cannot be asked to stop it: {error}"
            )),
        )
    })?;
    journal.note(&format!("process {process} was asked to stop it"));
    let is_newer = journal.newer().is_some();
    let left = || {
        if !is_newer {
            return journal.drive().ok().flatten().map(Asked::Left);
        }
        let is_left = journal.driver().is_none();
        is_left.then(|| journal.newer())?.map(Asked::LeftNewer)
    };
    if let Some(left) = waited_for(left, || stopping(journal)).await {
        return Ok(left);
    }
    println!(
        "Run {key} was asked to stop; process {process} has not ended it yet. yw run status shows when it has."
    );
    Ok(Asked::AtWork)
}

/// What `look` finds, or nothing once `patience` is over. That may be less at a later look: a wait once
/// allowed is not cut short, as what shortens it is often what is waited for.
async fn waited_for<T>(look: impl Fn() -> Option<T>, patience: impl Fn() -> Duration) -> Option<T> {
    let from = Instant::now();
    let mut longest = Duration::ZERO;
    loop {
        longest = longest.max(patience());
        let is_over = from.elapsed() >= longest;
        let found = look();
        if found.is_some() || is_over {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The signals that ask this process to end, heard until this is dropped. Their handlers only set
/// atomics.
pub(super) struct Signals {
    received: Arc<std::sync::atomic::AtomicUsize>,
    registrations: Vec<signal_hook::SigId>,
}

impl Signals {
    /// The name of the last one that came; none when none did.
    fn name(&self) -> Option<&'static str> {
        use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
        match i32::try_from(self.received.load(Ordering::SeqCst)) {
            Ok(SIGTERM) => Some("SIGTERM"),
            Ok(SIGINT) => Some("SIGINT"),
            Ok(SIGHUP) => Some("SIGHUP"),
            _ => None,
        }
    }
}

impl Drop for Signals {
    fn drop(&mut self) {
        for id in self.registrations.drain(..) {
            signal_hook::low_level::unregister(id);
        }
    }
}

/// Notes in a run's journal which signal asked its driver to end: on the driver's thread, also when it
/// returns early.
pub(super) struct SignalLog<'a> {
    journal: &'a Journal,
    signals: Signals,
}

impl Drop for SignalLog<'_> {
    fn drop(&mut self) {
        if let Some(name) = self.signals.name() {
            self.journal.note(&format!("stop_signal {name}"));
        }
    }
}

/// Sets the flag it answers once a signal asks this process to end, and notes in the journal which.
pub(super) fn stop_on_signals(journal: &Journal) -> (Arc<AtomicBool>, SignalLog<'_>) {
    let (stop, signals) = signals();
    (stop, SignalLog { journal, signals })
}

/// Sets the flag it answers once a signal asks this process to end.
pub(super) fn signals() -> (Arc<AtomicBool>, Signals) {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    use signal_hook::flag;
    let stop = Arc::new(AtomicBool::new(false));
    let mut signals = Signals {
        received: Arc::default(),
        registrations: Vec::new(),
    };
    for signal in [SIGTERM, SIGINT, SIGHUP] {
        let value = usize::try_from(signal).unwrap_or_default();
        for registration in [
            flag::register(signal, Arc::clone(&stop)),
            flag::register_usize(signal, Arc::clone(&signals.received), value),
        ] {
            match registration {
                Ok(id) => signals.registrations.push(id),
                Err(error) => {
                    tracing::debug!(error = %error, "could not register run signal handler")
                }
            }
        }
    }
    (stop, signals)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[tokio::test]
    async fn a_run_let_go_is_seen_though_less_time_is_allowed_by_then() {
        let looks = Cell::new(0);
        let let_go = || {
            looks.set(looks.get() + 1);
            (looks.get() == 3).then_some("let go")
        };
        // The last picture gets through after the first look, and nothing more is waited for.
        let patience = || match looks.get() {
            0 => Duration::from_secs(60),
            _ => Duration::ZERO,
        };
        assert_eq!(waited_for(let_go, patience).await, Some("let go"));
    }

    #[tokio::test]
    async fn what_happened_by_the_end_of_the_wait_is_seen() {
        let found = waited_for(|| Some("let go"), || Duration::ZERO).await;
        assert_eq!(found, Some("let go"));
        let never = waited_for(|| None::<()>, || Duration::ZERO).await;
        assert_eq!(never, None);
    }
}
