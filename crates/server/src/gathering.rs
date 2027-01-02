//! What people write into open documents, made versions once it has waited long enough, as a background task.

use std::sync::Arc;
use std::time::Duration;

use yw_app::use_cases::UseCases;

use crate::stream::StopSignal;

/// How often it is looked for.
pub const GATHER_EVERY: Duration = Duration::from_secs(5);

/// Runs a pass at once and then one every `every`, until `stop` is given. A pass that is running when the stop
/// comes ends where it is: what it left is in the database, and the next start goes on with it.
pub async fn run_gathering(app: Arc<UseCases>, every: Duration, mut stop: StopSignal) {
    tracing::info!(
        every_s = every.as_secs(),
        "making versions of what is written live is scheduled"
    );
    loop {
        tokio::select! {
            gathered = app.gather_live_documents.execute() => {
                if let Err(error) = gathered {
                    tracing::error!(code = error.code(), error = ?error, "the documents that were written live could not be listed");
                }
            }
            () = stop.stopped() => return,
        }
        tokio::select! {
            () = tokio::time::sleep(every) => {}
            () = stop.stopped() => return,
        }
    }
}
