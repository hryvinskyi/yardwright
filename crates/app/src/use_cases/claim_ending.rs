//! What every way of ending a claim does, and how its holder is told.

use time::OffsetDateTime;

use yw_domain::claim::Claim;
use yw_domain::event::EventKind;
use yw_domain::handover::{AreaMove, WithdrawReason, Withdrawal};
use yw_domain::item::ItemStatus;
use yw_domain::message::Importance;
use yw_domain::ref_scheme::RefSchemeRegistry;

use crate::error::AppError;
use crate::named::{ItemName, Names};
use crate::ports::IdGen;
use crate::use_cases::claim_notice::ClaimNotice;
use crate::use_cases::grant_endings::end_orphaned_grants;
use crate::use_cases::handover::Handovers;
use crate::use_cases::lookups::existing_item;
use crate::use_cases::writing::titled_body;
use crate::work::Work;

/// Removes a claim together with the paths recorded as shared under it, its footprints and every
/// overlap that names it.
pub(crate) async fn remove_claim(work: &mut Work, claim: &Claim) -> Result<(), AppError> {
    let project = work.project_id();
    work.delete_shared_paths(project, claim.item).await?;
    work.delete_footprints(project, claim.item).await?;
    work.delete_overlaps_of(project, claim.item).await?;
    work.delete_claim(project, claim.item).await?;
    Ok(())
}

/// What ending a claim leaves behind: the item's new status and the event that records the end.
pub(crate) struct Ending {
    pub(crate) status: ItemStatus,
    pub(crate) event: EventKind,
}

/// Ends the claim inside the transaction: it is closed ([`close_claim`]), the grants that rested on
/// it end with it, and what other claims waited for it to hand over moves to them.
pub(crate) async fn end_claim(
    work: &mut Work,
    claim: &Claim,
    ending: Ending,
    handovers: &Handovers<'_>,
) -> Result<(), AppError> {
    close_claim(work, claim, ending, handovers).await?;
    end_orphaned_grants(work, handovers.now).await?;
    handovers.settle(work).await?;
    Ok(())
}

/// Closes the claim inside the transaction: the waits it had end (`wait_withdrawn`, the debt holders
/// asked told so), the claim, its shared paths and its footprints go, the item takes its new status
/// and the end is recorded. The grants that rested on the claim and the areas other claims wait for
/// it to hand over are left to the caller: one that closes several claims settles them once, after
/// the last, since settling reads every claim of the project and would hand over to, ask or tell
/// somebody about a claim that is closed next.
pub(crate) async fn close_claim(
    work: &mut Work,
    claim: &Claim,
    ending: Ending,
    handovers: &Handovers<'_>,
) -> Result<(), AppError> {
    let project = work.project_id();
    if !claim.pending.is_empty() {
        let claims = work.claims(project).await?;
        let names = Names::load(work).await?;
        for (area, pending) in &claim.pending {
            let withdrawal = Withdrawal {
                moved: AreaMove {
                    area: area.clone(),
                    from: pending.from,
                    to: claim.item,
                },
                reason: WithdrawReason::Ended,
                request: pending.request,
            };
            handovers
                .withdraw(work, &names, &claims, &withdrawal)
                .await?;
        }
    }
    remove_claim(work, claim).await?;
    work.set_item_status(project, claim.item, ending.status)
        .await?;
    work.record(handovers.now, ending.event).await?;
    Ok(())
}

/// Tells the claim's holder what became of their claim, in the claim's conversation
/// ([`ClaimNotice`]): the message opens with `opening` and a colon, so it says first what happened,
/// and `text` writes the rest from how the item is named (its reference, or `#` and its id) and its
/// title. It is of normal importance and asks no acknowledgement.
pub(crate) async fn tell_holder(
    work: &mut Work,
    ids: &dyn IdGen,
    schemes: &RefSchemeRegistry,
    claim: &Claim,
    opening: &str,
    text: impl FnOnce(&str, &str) -> String,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let item = ItemName::of(&existing_item(work, claim.item).await?, schemes);
    let lead = format!("{opening}: {}", text(&item.label(), item.title.as_str()));
    ClaimNotice {
        claim,
        item: &item,
        body: titled_body(&lead, None)?,
        importance: Importance::Normal,
    }
    .send(work, ids, now)
    .await?;
    Ok(())
}
