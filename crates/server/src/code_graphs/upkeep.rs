//! What is done for the graphs without being asked: the checks that a stop of the server broke off, and
//! the hourly sweep.

use std::sync::Arc;
use std::time::Duration;

use super::Graphs;
use crate::stream::StopSignal;

/// How long it is between two passes over the checks that were broken off.
pub const CHECK_AGAIN: Duration = Duration::from_secs(1);

/// How often what nobody needs any more is let go of.
pub const SWEEP_GRAPHS_EVERY: Duration = Duration::from_secs(60 * 60);

/// How much longer it is to the next pass after one that failed.
const AFTER_A_FAILURE: u32 = 60;

/// Goes on with the checks of publications that were under way when the server stopped, a pass every
/// `pause`, until none is left or `stop` is given.
pub async fn run_checks(graphs: Arc<Graphs>, pause: Duration, mut stop: StopSignal) {
    loop {
        let wait = match graphs.resume.execute().await {
            Ok(0) => return,
            Ok(left) => {
                tracing::debug!(left, "publications are being checked");
                pause
            }
            Err(error) => {
                tracing::error!(code = error.code(), error = ?error, "publications that were being checked could not be gone on with");
                pause * AFTER_A_FAILURE
            }
        };
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = stop.stopped() => return,
        }
    }
}

/// Lets go of what the settings of no project keep, at once and then every `every`, until `stop` is
/// given. A sweep that is running then comes to its end first.
pub async fn run_graph_sweep(graphs: Arc<Graphs>, every: Duration, mut stop: StopSignal) {
    loop {
        match graphs.sweep.execute().await {
            Ok(swept) => tracing::info!(
                repositories = swept.shelves,
                publications = swept.publications,
                generations = swept.generations,
                facts = swept.facts,
                texts = swept.texts,
                vectors = swept.vectors,
                "the graphs of code were swept"
            ),
            Err(error) => {
                tracing::error!(code = error.code(), error = ?error, "the graphs of code could not be swept");
            }
        }
        tokio::select! {
            () = tokio::time::sleep(every) => {}
            () = stop.stopped() => return,
        }
    }
}
