//! What the program logs while a test runs.

use std::io::{self, Write};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use tracing::Dispatch;
use tracing::level_filters::LevelFilter;
use tracing::subscriber::DefaultGuard;
use tracing_subscriber::util::SubscriberInitExt;

use yw_server::commands::logger;

/// A second log, which keeps nothing. While a process has one log, whether a line is written at all
/// is settled for every thread by the first thread to reach it, and the other tests of this binary
/// run on threads without a log. With two, every line asks each log there is.
static BESIDE: LazyLock<Dispatch> = LazyLock::new(|| Dispatch::new(tracing_subscriber::registry()));

/// Everything the log wrote, shared with the writer the log is given.
#[derive(Clone, Default)]
pub struct Captured(Arc<Mutex<Vec<u8>>>);

impl Captured {
    /// Starts the capture of what this thread logs, for as long as the guard lives.
    pub fn listen(&self) -> DefaultGuard {
        LazyLock::force(&BESIDE);
        let writer = self.clone();
        logger(LevelFilter::TRACE, move || writer.clone()).set_default()
    }

    /// Asks every line again which logs there are. One that another thread was reaching while the
    /// capture started may have asked no log.
    pub fn begin(&self) {
        tracing::callsite::rebuild_interest_cache();
    }

    /// What was logged so far.
    pub fn text(&self) -> String {
        let bytes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
