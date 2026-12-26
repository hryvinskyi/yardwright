//! The listing of the runs on this machine, each settled and told to the server on the way.

use std::time::Duration;

use tokio::sync::OnceCell;

use yw_client::credentials::CredentialKey;
use yw_client::state::StateDir;

use super::super::item_files;
use super::super::journal::Journal;
use super::super::report::{LAST_WORD, ReportedWork, SETTLING, is_due};
use super::reviewed::{Seen, waits_for_a_review};
use super::telling::{line, summary, write_stages};
use super::{principal, printed};
use crate::context::Context;
use crate::failure::Failure;

/// Lists the runs on this machine, settles each whose pull request was merged or closed, and tells
/// the server where the runs stand of which it has not heard.
///
/// # Errors
/// A [`Failure`] when local settings or settlement cannot be read or recorded.
pub async fn status(ctx: &Context) -> Result<(), Failure> {
    let locations = ctx.locations()?;
    let scope = match ctx.checkout()? {
        Some(checkout) => Some(CredentialKey {
            server: checkout.config().server.clone(),
            project: checkout.config().project.clone(),
        }),
        None => ctx.credentials()?.sole_key().map_err(|_| {
            Failure::config(
                "unreadable_credentials",
                "The project sign-in could not be read.",
            )
        })?,
    };
    let journals = scope.map_or_else(Vec::new, |key| {
        let state = StateDir::new(locations.state_dir(), &key);
        Journal::all(state.runs(), &principal(ctx))
    });
    let mut records = Vec::new();
    // Asked for by the first run that needs it, and once: a server away for one is away for all.
    let connection = OnceCell::new();
    let mut patience = LAST_WORD;
    for journal in journals {
        let Ok(mut current) = journal.read() else {
            continue;
        };
        if journal.driver().is_none() {
            current.interrupt_stage();
            item_files::clear(&journal, &current);
            printed::delete_old(&journal, &current);
        }
        let waits = waits_for_a_review(&current);
        let turn = waits
            .then(|| journal.look())
            .transpose()
            .unwrap_or_else(|error| {
                tracing::debug!(error = %error, "a run's pull request could not be looked at in turn");
                None
            })
            .flatten();
        // The process whose turn it is needs the hold on the run next, and says all that is due.
        if waits && turn.is_none() {
            records.push(current);
            continue;
        }
        let seen = if waits {
            let server = connection.get_or_init(|| async { ctx.connect().await.ok() });
            server.await.as_ref().and_then(|_| Seen::of(&current))
        } else {
            None
        };
        if seen.is_none() && (patience.is_zero() || !is_due(&journal, &current)) {
            records.push(current);
            continue;
        }
        // What was seen is not lost to a process that only tells the server of the run.
        let held_for = if seen.is_some() {
            SETTLING
        } else {
            Duration::ZERO
        };
        let driving = match journal.settle_within(held_for).await {
            Ok(Some(driving)) => driving,
            Ok(None) => {
                records.push(current);
                continue;
            }
            Err(error) => {
                tracing::debug!(error = %error, "a run's journal could not be locked");
                records.push(current);
                continue;
            }
        };
        let mut record = match journal.read() {
            Ok(record) => record,
            Err(error) => {
                tracing::debug!(error = %error, "a run's journal could not be read");
                continue;
            }
        };
        record.interrupt_stage();
        let server = connection.get_or_init(|| async { ctx.connect().await.ok() });
        if let Some(connection) = server.await {
            if let Some(seen) = seen {
                seen.settle(connection, &journal, &mut record).await?;
            }
            if !patience.is_zero() && is_due(&journal, &record) {
                patience = ReportedWork::new(connection, &journal, driving).finish(patience);
            }
        }
        records.push(record);
    }
    let summaries: Vec<_> = records.iter().map(summary).collect();
    ctx.printer.show(&summaries, || {
        if records.is_empty() {
            return "No runs on this machine.".to_owned();
        }
        records
            .iter()
            .map(|record| {
                let mut shown = line(record);
                shown.push('\n');
                write_stages(&mut shown, record);
                shown
            })
            .collect::<Vec<_>>()
            .join("\n")
    });
    Ok(())
}
