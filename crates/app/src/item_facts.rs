//! What yw computes about an item from what it was told, rather than what members wrote on it:
//! the pull requests reported for it with the state last reported, the commit each was merged as
//! and the environments that commit reached, and the footprints of its claim's branches. None of
//! it is stored on the item; it is worked out each time it is read.

use yw_domain::commit::CommitSha;
use yw_domain::event::{EventKind, PrMerged, PrReported, ReviewStarted};
use yw_domain::ids::MemberId;
use yw_domain::item::Environment;
use yw_domain::radar::Footprint;
use yw_domain::review::{ClaimState, PrRef};

/// What is computed about an item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComputedLinks {
    /// Its pull requests, in the order each was first recorded.
    pub pull_requests: Vec<ReportedPr>,
    /// What its claim's branches change against their base, by repository.
    pub footprints: Vec<Footprint>,
}

impl ComputedLinks {
    /// The item's pull requests last reported merged, in the order each was first recorded.
    pub fn merged(self) -> Vec<PrRef> {
        self.pull_requests
            .into_iter()
            .filter(|reported| reported.state == PrState::Merged)
            .map(|reported| reported.pr)
            .collect()
    }

    /// The pull request that the work of a claim waits in: of those its review recorded, the first
    /// that is open.
    pub fn open_pull(&self, claim: &ClaimState) -> Option<&PrRef> {
        self.pull_requests
            .iter()
            .find(|reported| reported.state == PrState::Open && claim.records(&reported.pr))
            .map(|reported| &reported.pr)
    }
}

/// A pull request of an item with the state last reported of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportedPr {
    /// The pull request.
    pub pr: PrRef,
    /// Its state.
    pub state: PrState,
    /// The commit it was merged as, once the tracker said so.
    pub merge_commit: Option<CommitSha>,
    /// The environments that commit reached, by name.
    pub deployed_to: Vec<Environment>,
    /// Whether it merges into its base without a conflict, when it is open and that was reported.
    pub merges_cleanly: Option<bool>,
}

impl ReportedPr {
    /// A pull request in `state`, its merge commit not known.
    pub const fn new(pr: PrRef, state: PrState) -> Self {
        Self {
            pr,
            state,
            merge_commit: None,
            deployed_to: Vec::new(),
            merges_cleanly: None,
        }
    }
}

/// The state of a pull request as last reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrState {
    /// Recorded on the item's claim, and neither merged nor closed since.
    Open,
    /// Merged.
    Merged,
    /// Closed without being merged.
    Closed,
}

/// The names of the event kinds [`pull_requests`] reads.
pub const PULL_REQUEST_EVENTS: [&str; 4] =
    ["review_started", "pr_merged", "pr_closed", "pr_dropped"];

/// The pull requests an item's events report, oldest event first: a pull request recorded on its
/// claim is open until it is reported merged or closed, and one its holder dropped is not the
/// item's any more until it is recorded again. A pull request keeps the place it was first
/// recorded in; one reported merged or closed whose recording the log no longer holds still
/// counts. A recording that names a pull request already merged or closed leaves it as it is.
pub fn pull_requests(events: &[EventKind]) -> Vec<ReportedPr> {
    let mut known: Vec<ReportedPr> = Vec::new();
    for event in events {
        match event {
            EventKind::ReviewStarted(ReviewStarted { prs, .. }) => {
                for pr in prs {
                    if !known.iter().any(|reported| reported.pr == *pr) {
                        known.push(ReportedPr::new(pr.clone(), PrState::Open));
                    }
                }
            }
            EventKind::PrMerged(PrMerged { pr, .. }) => set(&mut known, pr, PrState::Merged),
            EventKind::PrClosed(PrReported { pr, .. }) => set(&mut known, pr, PrState::Closed),
            EventKind::PrDropped(PrReported { pr, .. }) => {
                known.retain(|reported| reported.pr != *pr);
            }
            _ => {}
        }
    }
    known
}

/// The pull requests of an item with the one its work stands in first: the open ones, then the merged,
/// then the closed; those of one state stay in the order they were recorded.
pub fn foremost_first(mut pulls: Vec<ReportedPr>) -> Vec<ReportedPr> {
    pulls.sort_by_key(|pull| match pull.state {
        PrState::Open => 0,
        PrState::Merged => 1,
        PrState::Closed => 2,
    });
    pulls
}

/// Gives a pull request the state reported, adding it when it is not known.
fn set(known: &mut Vec<ReportedPr>, pr: &PrRef, state: PrState) {
    match known.iter_mut().find(|reported| reported.pr == *pr) {
        Some(reported) => reported.state = state,
        None => known.push(ReportedPr::new(pr.clone(), state)),
    }
}

/// Who last recorded a pull request on the item, or whether the holder dropped it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LabelAssociation {
    Member(MemberId),
    Dropped,
}

/// What an item event says about who can file labels for this pull request.
pub(crate) fn label_association(event: &EventKind, pr: &PrRef) -> Option<LabelAssociation> {
    match event {
        EventKind::ReviewStarted(review) if review.prs.contains(pr) => {
            Some(LabelAssociation::Member(review.member))
        }
        EventKind::PrMerged(merge) if merge.pr == *pr => {
            Some(LabelAssociation::Member(merge.member))
        }
        EventKind::PrClosed(report) if report.pr == *pr => {
            Some(LabelAssociation::Member(report.member))
        }
        EventKind::PrDropped(report) if report.pr == *pr => Some(LabelAssociation::Dropped),
        _ => None,
    }
}

#[cfg(test)]
#[path = "item_facts/label_association.rs"]
mod label_association;
#[cfg(test)]
mod tests;
