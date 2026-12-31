//! The signals that ask this process to end.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::{SigId, flag, low_level};

use crate::failure::Failure;

/// The signals that ask this process to end, heard until this is dropped. Their handlers only set
/// atomics.
pub(super) struct Signals {
    received: Arc<AtomicUsize>,
    registrations: Vec<SigId>,
}

impl Signals {
    /// The name of the last one that came; none when none did.
    pub(super) fn name(&self) -> Option<&'static str> {
        match i32::try_from(self.received.load(Ordering::SeqCst)) {
            Ok(SIGTERM) => Some("SIGTERM"),
            Ok(SIGINT) => Some("SIGINT"),
            Ok(SIGHUP) => Some("SIGHUP"),
            _ => None,
        }
    }

    /// Hears them no more, and lets the next Ctrl-C or SIGTERM end this process, also one that was begun to
    /// ignore them. Without this it would be passed over. SIGHUP stays passed over: whoever reads from a
    /// terminal that was closed gets the end of the input, and `nohup` goes on.
    pub(super) fn give_back(self) {
        for signal in [SIGTERM, SIGINT] {
            let always = Arc::new(AtomicBool::new(true));
            if let Err(error) = flag::register_conditional_default(signal, always) {
                tracing::debug!(%error, "a signal could not be given back");
            }
        }
    }
}

impl Drop for Signals {
    fn drop(&mut self) {
        for id in self.registrations.drain(..) {
            low_level::unregister(id);
        }
    }
}

/// How a command ends that such a signal stopped before it had anything to keep.
pub(super) fn stopped() -> Failure {
    Failure::unreachable("stopped", "Stopped.")
}

/// Sets the flag it answers once a signal asks this process to end.
pub(super) fn signals() -> (Arc<AtomicBool>, Signals) {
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
                Err(error) => tracing::debug!(%error, "a signal handler could not be registered"),
            }
        }
    }
    (stop, signals)
}
