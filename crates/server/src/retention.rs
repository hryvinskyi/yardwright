//! The daily retention: conversations quiet past their date, old events and ended browser sessions
//! removed, and the projects whose time ran out erased, while the server serves, once when it starts
//! and then once a day.

use std::sync::Arc;
use std::time::Duration;

use yw_app::use_cases::UseCases;

use crate::stream::StopSignal;

/// How often the retention runs.
pub const RETAIN_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Runs one pass at once and then one every `every` until `stop` is given. A project that fails is
/// logged and the others are applied. When the stop comes, what is removed from the projects that stay
/// is finished first, and an erasing ends where it is: the next pass goes on with what is left.
pub async fn run_retention(app: Arc<UseCases>, every: Duration, mut stop: StopSignal) {
    tracing::info!(every_s = every.as_secs(), "the retention is scheduled");
    loop {
        match app.prune.execute().await {
            Ok(report) => {
                for (project, error) in &report.failed {
                    tracing::error!(project = %project, code = error.code(), error = ?error, "the retention could not be applied to a project");
                }
                for (project, counts) in &report.pruned {
                    tracing::info!(
                        project = %project,
                        threads = counts.threads,
                        messages = counts.messages,
                        events = counts.events,
                        "records past their date were removed"
                    );
                }
                if report.ui_sessions > 0 {
                    tracing::debug!(
                        ui_sessions = report.ui_sessions,
                        "ended browser sessions were removed"
                    );
                }
            }
            Err(error) => {
                tracing::error!(code = error.code(), error = ?error, "the retention could not list the projects");
            }
        }
        tokio::select! {
            () = erase_ended(&app) => {}
            () = stop.stopped() => return,
        }
        tokio::select! {
            () = tokio::time::sleep(every) => {}
            () = stop.stopped() => return,
        }
    }
}

/// Erases every project whose time ran out, and logs what became of each.
async fn erase_ended(app: &UseCases) {
    let report = match app.erase_ended.execute().await {
        Ok(report) => report,
        Err(error) => {
            tracing::error!(code = error.code(), error = ?error, "the projects whose time ran out could not be listed");
            return;
        }
    };
    for project in &report.erased {
        tracing::info!(%project, "a project whose time ran out was erased");
    }
    for (project, error) in &report.failed {
        tracing::error!(%project, code = error.code(), error = ?error, "a project whose time ran out could not be erased");
    }
}
