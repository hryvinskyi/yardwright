//! The sender of notifications: what the sweep recorded for members outside their sessions, sent
//! through their channels on a schedule, and the messages that link a Telegram chat answered.

use std::sync::Arc;
use std::time::Duration;

use yw_app::use_cases::UseCases;

use crate::stream::StopSignal;

/// How often the sender runs.
pub const NOTIFY_EVERY: Duration = Duration::from_secs(15);

/// Sends every `every` until `stop` is given: the notifications that are due first, then the
/// messages the bot received that link a chat. A group or project that fails is logged and the
/// others are handled; a pass already running when the stop comes is finished first, so a send it
/// made is recorded before the store closes.
pub async fn run_notifier(app: Arc<UseCases>, every: Duration, mut stop: StopSignal) {
    tracing::info!(every_s = every.as_secs(), "the notifier is scheduled");
    loop {
        tokio::select! {
            () = tokio::time::sleep(every) => {}
            () = stop.stopped() => return,
        }
        send_notifications(&app).await;
        take_links(&app).await;
        if let Err(error) = app.run_questions.send_pending().await {
            tracing::error!(code = error.code(), "could not send pending questions");
        }
    }
}

async fn send_notifications(app: &UseCases) {
    match app.send_notifications.execute().await {
        Ok(report) => {
            for (project, error) in &report.failed {
                tracing::error!(project = %project, code = error.code(), error = ?error, "the notifications of a project could not be sent");
            }
            if report.groups > 0 {
                tracing::debug!(
                    groups = report.groups,
                    notices = report.notices,
                    sent = report.sent,
                    retried = report.retried,
                    given_up = report.given_up,
                    withdrawn = report.withdrawn,
                    dropped = report.dropped,
                    waiting = report.waiting,
                    broken = report.broken,
                    "the due notifications were sent"
                );
            }
        }
        Err(error) => {
            tracing::error!(code = error.code(), error = ?error, "the notifier could not list the notifications that are due");
        }
    }
}

async fn take_links(app: &UseCases) {
    match app.take_channel_links.execute().await {
        Ok(report) => {
            if report.read > 0 {
                tracing::debug!(
                    read = report.read,
                    linked = report.linked,
                    refused = report.refused,
                    stale = report.stale,
                    "the bot's messages were read"
                );
            }
        }
        Err(error) => {
            tracing::error!(code = error.code(), error = ?error, "the bot's messages could not be answered");
        }
    }
}
