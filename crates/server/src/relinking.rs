//! The links to documents that were moved, rewritten as a background task: shortly after a document moves, and
//! every [`RELINK_EVERY`] for what a pass left because it was cut off or failed.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

use yw_app::use_cases::UseCases;

use crate::adapters::Wakeup;
use crate::stream::StopSignal;

/// How often the links are looked after when nothing wakes the task.
pub const RELINK_EVERY: Duration = Duration::from_secs(10);

/// Runs a pass at once, every `every` and after each write that `wakeups` announces, until `stop` is given.
/// The writes that come during a pass are followed by one pass together. A pass that is running when the stop
/// comes ends where it is: what it has not stored yet is left to the next start.
pub async fn run_relinking(
    app: Arc<UseCases>,
    every: Duration,
    mut wakeups: broadcast::Receiver<Wakeup>,
    mut stop: StopSignal,
) {
    tracing::info!(
        every_s = every.as_secs(),
        "the rewriting of links is scheduled"
    );
    let mut listening = true;
    loop {
        wakeups = wakeups.resubscribe();
        tokio::select! {
            () = relink(&app) => {}
            () = stop.stopped() => return,
        }
        tokio::select! {
            () = tokio::time::sleep(every) => {}
            woken = wakeups.recv(), if listening => {
                listening = !matches!(woken, Err(RecvError::Closed));
            }
            () = stop.stopped() => return,
        }
    }
}

async fn relink(app: &UseCases) {
    if let Err(error) = app.rewrite_document_links.execute().await {
        tracing::error!(code = error.code(), error = ?error, "the projects whose links are to be rewritten could not be listed");
    }
}
