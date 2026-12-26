//! Stopping runs: asking the process at a run's work to end it, ending a run that has none, and
//! hearing the signals that ask it of this process.

use super::super::journal::driving::Driving;
use super::*;

/// Stops a run: the process at its work is asked to end it, or, with none at it, it is ended here.
///
/// # Errors
/// A [`Failure`] when the server cannot be reached, the run does not exist, or its process cannot
/// be asked.
pub(in crate::commands::run) async fn stop(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let _driving = match journal.driver() {
        None => lock_run(&connection, &journal, key).await?,
        Some(process) => match ask_to_stop(key, &journal, process).await? {
            None => return Ok(()),
            Some(driving) => {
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
        println!("Run {key} is {}: there is nothing to stop.", state.name());
        return Ok(());
    }
    journal.note("stopped with no process at its work");
    end_here(&connection, &journal, &mut record, Step::Stopped, ctx).await?;
    println!("{}", line(&record));
    Ok(())
}

/// How long `yw run stop` waits, beyond the grace an agent has, for the process at a run's work to
/// end it.
const STOP_WAIT: Duration = Duration::from_secs(30);

/// Asks `process`, at the run's work, to stop it, and waits for it to. The lock it left, or none
/// while it still holds it.
async fn ask_to_stop(
    key: &RunKey,
    journal: &Journal,
    process: u32,
) -> Result<Option<Driving>, Failure> {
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
    let deadline = Instant::now() + Agents::GRACE + STOP_WAIT;
    while Instant::now() < deadline {
        if let Ok(Some(ended)) = journal.drive() {
            return Ok(Some(ended));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    println!(
        "Run {key} was asked to stop; process {process} has not ended it yet. yw run status shows when it has."
    );
    Ok(None)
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
