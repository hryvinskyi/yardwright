//! Letting another member edit inside an area: `grant`, `ask-grant` and `revoke-grant`.

use yw_client::api::{AskOutcome, GrantAskRequest, GrantAsked, GrantRequest};
use yw_domain::grant::GrantDecision;

use crate::cli::{AskGrantArgs, GrantArgs, RevokeGrantArgs};
use crate::context::Context;
use crate::failure::Failure;
use crate::output::item_label;

/// Lets another member edit inside an area the caller holds, for the grantee's item.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn grant(args: GrantArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let granted = connection
        .client
        .grant(&GrantRequest {
            item,
            area: args.area,
            to: args.to,
        })
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&granted, || {
        format!(
            "{} may edit in {} for {}.",
            granted.grant.to,
            granted.grant.area,
            item_label(granted.item.as_ref(), granted.grant.item)
        )
    });
    Ok(())
}

/// Revokes a grant; the server decides whether the caller may, as its grantor or an admin.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn revoke_grant(args: RevokeGrantArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let revoked = connection
        .client
        .revoke_grant(args.id)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&revoked, || {
        format!(
            "Revoked grant {}: {} may no longer edit in {} for {}.",
            revoked.grant.id,
            revoked.grant.to,
            revoked.grant.area,
            item_label(None, revoked.grant.item)
        )
    });
    Ok(())
}

/// Asks whoever holds an area for a grant there, for the caller's claim on an item.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn ask_grant(args: AskGrantArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let asked = connection
        .client
        .ask_grant(&GrantAskRequest {
            item,
            area: args.area,
        })
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&asked, || asked_text(&asked));
    Ok(())
}

/// What asking for a grant came to, as a sentence.
fn asked_text(asked: &GrantAsked) -> String {
    let area = &asked.area;
    let item = asked.item.label();
    let holder = asked
        .holder
        .as_ref()
        .map_or_else(|| "its holder".to_owned(), ToString::to_string);
    let holder_item = asked
        .holder_item
        .as_ref()
        .map_or_else(String::new, |named| format!(" on {}", named.label()));
    match asked.outcome {
        AskOutcome::Asked => {
            let thread = asked
                .thread_id
                .map_or_else(String::new, |thread| format!(" (conversation {thread})"));
            format!(
                "Asked {holder}, whose claim{holder_item} holds {area}, for a grant there for {item}{thread}. Their answer arrives in that conversation; do not edit in {area} until they grant it."
            )
        }
        AskOutcome::Free => {
            format!("Nobody holds {area} through a live claim: no grant is needed for {item}.")
        }
        AskOutcome::Own => format!("Your own claim holds {area}: no grant is needed."),
        AskOutcome::Granted => match asked.grant_id {
            Some(grant) => {
                let why = asked.decision().and_then(GrantDecision::why).map_or_else(
                    || {
                        format!(
                            "for a reason this yw does not know ({})",
                            asked.decided.as_deref().unwrap_or("none given")
                        )
                    },
                    |why| format!("because {why}"),
                );
                format!(
                    "yw granted you edits in {area} for {item} on {holder}'s behalf, {why} (grant {grant}). You may edit there now."
                )
            }
            None => format!("{holder} already granted you edits in {area} for {item}."),
        },
    }
}
