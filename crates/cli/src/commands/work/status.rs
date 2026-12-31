//! `yw status`: who works on what.

use std::fmt::Write as _;

use time::OffsetDateTime;

use yw_client::api::{HeldItem, WideAreaState, WideClaim};

use crate::context::Context;
use crate::failure::Failure;
use crate::output::{base_moved_text, claim_text, escalation_line, item_line, overlap_line};

/// Shows the live and stale claims and the areas they hold.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn status(ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let status = connection
        .client
        .status()
        .await
        .map_err(|error| connection.failed(error))?;
    if let Err(error) = connection
        .state
        .remember_status(&status, OffsetDateTime::now_utc())
    {
        tracing::debug!(error = %error, "the status could not be cached");
    }
    ctx.printer.show(&status, || {
        let mut text = String::new();
        let section = |text: &mut String, title: &str, held: &[HeldItem]| {
            if held.is_empty() {
                return;
            }
            let _ = writeln!(text, "{title}:");
            for entry in held {
                let _ = writeln!(
                    text,
                    "  {} — {}{}",
                    item_line(&entry.item),
                    claim_text(&entry.claim),
                    base_moved_text(&status.moved_bases(entry.item.id))
                );
            }
        };
        section(&mut text, "Live claims", &status.live);
        section(&mut text, "Stale claims", &status.stale);
        if !status.wide.is_empty() {
            let _ = writeln!(
                text,
                "Wide claims (they hold none of their areas; a holder's acknowledgement grants the edit):"
            );
            for wide in &status.wide {
                let _ = writeln!(text, "  {}", wide_line(wide));
            }
        }
        if !status.escalations.is_empty() {
            let _ = writeln!(text, "Escalations waiting for an arbiter:");
            for escalation in &status.escalations {
                let _ = writeln!(text, "  {}", escalation_line(escalation));
            }
        }
        if !status.overlaps.is_empty() {
            let _ = writeln!(
                text,
                "Overlaps (each claim's conversation says which change lands first; the other rebases once it merges):"
            );
            for overlap in &status.overlaps {
                let _ = writeln!(text, "  {}", overlap_line(overlap));
            }
        }
        if text.is_empty() {
            text.push_str("Nobody holds anything.");
        }
        if let Some(since) = status.integration_silent_since {
            let _ = write!(
                text,
                "\nThe integration has been silent since {}: merges complete no claims and pull request statuses go stale until it calls again.",
                crate::commands::slot::clock(since)
            );
        }
        text
    });
    Ok(())
}

/// One line for a live wide claim: its item, member, reason and where each area stands.
fn wide_line(wide: &WideClaim) -> String {
    let reason = wide
        .claim
        .wide
        .as_ref()
        .map(|scope| scope.reason.as_str())
        .unwrap_or_default();
    let areas: Vec<String> = wide
        .areas
        .iter()
        .map(|area| {
            let holder = area.holder.as_ref().map(ToString::to_string);
            let holder = holder.as_deref().unwrap_or("its holder");
            let how = match area.state {
                WideAreaState::Free => "free".to_owned(),
                WideAreaState::Granted => format!("acknowledged by {holder}"),
                WideAreaState::Waiting => format!("waiting for {holder}"),
                WideAreaState::Other => "in a state that a newer yw knows".to_owned(),
            };
            format!("{} ({how})", area.area)
        })
        .collect();
    format!(
        "{} — {}: {reason}; {}",
        item_line(&wide.item),
        wide.claim.holder,
        areas.join(", ")
    )
}
