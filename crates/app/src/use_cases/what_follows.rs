//! Whether more pull requests follow those of a claim in review, while nobody said: worked out from
//! where the claim has work, and from what its merges delivered. It is worked out again whenever a
//! branch or a pull request of the claim changes; a merge that delivers changes nothing of it.

use yw_domain::claim::Claim;
use yw_domain::event::EventKind;
use yw_domain::review::{More, PrRef, Review, Says, reckoned};
use yw_domain::settings::ProjectSettings;

use crate::error::AppError;
use crate::work::Work;

/// `claim` with whether more pull requests follow those of its review worked out as things stand now,
/// where nobody said; any other claim as it was.
///
/// # Errors
/// [`AppError::Store`] when the store fails.
pub(super) async fn reckoned_now(
    work: &mut Work,
    claim: Claim,
    settings: &ProjectSettings,
) -> Result<Claim, AppError> {
    let more = claim.state.review().map(Review::what_follows);
    if !more.is_some_and(More::is_reckoned) {
        return Ok(claim);
    }
    let delivered = delivered(work, &claim).await?;
    Ok(reckoned(claim, &delivered, settings))
}

/// What is said of a pull request that is recorded on `claim` by nobody who says whether more follow.
///
/// # Errors
/// [`AppError::Store`] when the store fails.
pub(super) async fn nobody_says(work: &mut Work, claim: &Claim) -> Result<Says, AppError> {
    let delivered = delivered(work, claim).await?;
    Ok(Says::Nobody { delivered })
}

/// The pull requests whose merge delivered work of `claim` since it was taken, as the log says: a
/// merge it says nothing more of is not among them. They tell something only of a claim with
/// branches in several repositories, and are read for such a claim alone.
async fn delivered(work: &mut Work, claim: &Claim) -> Result<Vec<PrRef>, AppError> {
    const PAGE: usize = 100;
    if claim.branches.len() < 2 {
        return Ok(Vec::new());
    }
    let project = work.project_id();
    let mut delivered = Vec::new();
    let mut before = None;
    loop {
        let events = work.item_events(project, claim.item, before, PAGE).await?;
        let of_the_claim = events
            .iter()
            .take_while(|event| event.at >= claim.claimed_at);
        for event in of_the_claim {
            if let EventKind::PrMerged(merge) = &event.kind
                && merge.delivered == Some(true)
            {
                delivered.push(merge.pr.clone());
            }
        }
        match events.last() {
            Some(oldest) if events.len() == PAGE && oldest.at >= claim.claimed_at => {
                before = Some(oldest.id);
            }
            _ => break,
        }
    }
    Ok(delivered)
}
