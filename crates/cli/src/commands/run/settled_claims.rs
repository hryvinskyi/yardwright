//! The end of a run whose pull request was merged or closed: what the server is told of it, claim by claim.

use yw_client::api::{RunReviewEnd, RunSettlementRequest};
use yw_domain::commit::CommitSha;
use yw_domain::review::PrRef;
use yw_run::{PublicationAttempt, PublicationTarget, Step};
use yw_run_local::{CheckedPrStatus, ObservedPull};

use super::super::journal::Journal;
use super::super::journal::record::{PendingCode, PendingNotice, PublicationPending, Record};
use super::claims::review_identity;
use super::handoff::{self, label_pending};
use super::saved::checkpoint;
use super::stepping::settle;
use crate::context::Connection;
use crate::failure::Failure;

/// What stands behind the merge of `pull` at the commit `merged`: the checks and the review of the work
/// published as `target`, and what was added after them.
fn merge_evidence(target: &PublicationTarget, pull: &PrRef, merged: &CommitSha) -> String {
    let judged = if target.unreviewed {
        "passed. No independent review was made."
    } else {
        "passed and independent review approved it."
    };
    let added = if *merged == target.head {
        String::new()
    } else {
        format!(" Commits added after it, up to {merged}, were not checked by the run.")
    };
    format!(
        "Pull request {pull} merged. Run {} checked commit {}. {} required checks {judged}{added}",
        target.run.as_str(),
        target.head,
        target.checks,
    )
}

/// What is told of the merge of `pull` at the commit `merged`, by the `attempt` that the run came to. Where
/// that only goes on from the commits of others, it vouches for what it published `earlier`; of work that it
/// only began from it has nothing to vouch for.
pub(super) fn evidence_of(
    attempt: &PublicationAttempt,
    earlier: Option<&PublicationTarget>,
    pull: &PrRef,
    merged: &CommitSha,
) -> String {
    let published = attempt.published_in().map(|_| &attempt.target);
    if let Some(published) = published.or(earlier) {
        return merge_evidence(published, pull, merged);
    }
    format!(
        "Pull request {pull} merged. Run {} began in it and published nothing there, so it \
         vouches for none of this work.",
        attempt.target.run.as_str(),
    )
}

/// Ends the claims of the run in `record` on the server, and the run with them, once `pull` was merged or closed
/// as it was `observed`. A claim that the server did not take is left for the next look.
pub(super) async fn settle_claims(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    pull: &PrRef,
    observed: &ObservedPull,
) -> Result<(), Failure> {
    let state = observed.status;
    let Some(attempt) = &record.publication else {
        return Ok(());
    };
    let end = match state {
        CheckedPrStatus::Merged(merged_at) => RunReviewEnd::Merged {
            base: record
                .apart
                .base
                .as_ref()
                .unwrap_or(&attempt.target.base)
                .clone(),
            merged_at,
            evidence: evidence_of(attempt, record.text_of.last(), pull, &observed.head),
        },
        CheckedPrStatus::Closed => RunReviewEnd::Closed,
        CheckedPrStatus::Open => return Ok(()),
    };
    let mut unfinished = false;
    for link in record
        .primary
        .clone()
        .into_iter()
        .chain(record.related.clone())
    {
        let item = link.item;
        if record.settled.contains(&item) || !handoff::has_its_work(record, item) {
            continue;
        }
        let request = RunSettlementRequest {
            identity: review_identity(&link, pull),
            end: end.clone(),
        };
        match connection.client.settle_run_review(item, &request).await {
            Ok(answer) => {
                if answer.completed {
                    journal.note(&format!("{pull} merged; #{item} done"));
                }
                record.settled.insert(item);
                checkpoint(journal, record)?;
            }
            Err(error) => {
                unfinished = true;
                let failure = connection.failed(error);
                if failure.code == "run_merge_pending" {
                    journal.note("merge_report_pending");
                    record.pending = Some(PublicationPending::Notice(PendingNotice::new(
                        PendingCode::MergeReportPending,
                    )));
                    checkpoint(journal, record)?;
                } else {
                    tracing::debug!(code = failure.code, "a run's claim settlement is pending");
                    journal.note("settlement_pending");
                    record.pending = Some(PublicationPending::Notice(PendingNotice::new(
                        PendingCode::SettlementIncomplete,
                    )));
                    checkpoint(journal, record)?;
                }
            }
        }
    }
    if unfinished {
        return Ok(());
    }
    let settlement_resolved = record.pending.as_ref().is_some_and(|pending| {
        matches!(
            pending.notice().code,
            PendingCode::MergeReportPending | PendingCode::SettlementIncomplete
        )
    });
    if settlement_resolved || !label_pending(record) {
        record.pending = None;
    }
    record.progress.run = settle(
        &record.progress.run,
        if matches!(state, CheckedPrStatus::Merged(_)) {
            Step::Merged
        } else {
            Step::Closed
        },
    );
    checkpoint(journal, record)
}

#[cfg(test)]
#[path = "settled_claims_tests.rs"]
mod tests;
