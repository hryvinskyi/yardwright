//! The items that the pull request of a run delivers beside its own.

use std::collections::BTreeSet;

use yw_domain::ids::ItemId;
use yw_domain::item::ItemKey;

use super::super::super::journal::record::LinkedClaim;
use super::super::claims::claims_now;
use crate::context::Connection;
use crate::failure::Failure;

/// The claims that the member has on the `related` items, for a run of `item`. One that is named twice counts
/// once, and so does that item itself.
///
/// # Errors
/// The refusal that names an item which the member does not hold, or which another run works for.
pub(super) async fn claims_on(
    related: Vec<ItemKey>,
    item: ItemId,
    connection: &Connection,
) -> Result<Vec<LinkedClaim>, Failure> {
    if related.is_empty() {
        return Ok(Vec::new());
    }
    let live = claims_now(connection).await?.live;
    let (mut seen, mut linked) = (BTreeSet::from([item]), Vec::new());
    for key in related {
        let item = connection.resolve(&key).await?;
        if !seen.insert(item) {
            continue;
        }
        let held = live
            .iter()
            .find(|held| held.item.id == item && held.claim.holder == connection.me.member.handle)
            .ok_or_else(|| {
                Failure::refused(
                    "related_claim_required",
                    format!("Claim related work item #{item} before adding it to a run."),
                )
            })?;
        if held.claim.run.is_some() {
            return Err(Failure::refused(
                "related_claim_managed",
                format!("Work item #{item} belongs to another managed run."),
            ));
        }
        linked.push(LinkedClaim {
            item,
            issue: held.item.external_ref.clone(),
            claimed_at: held.claim.claimed_at,
        });
    }
    Ok(linked)
}
