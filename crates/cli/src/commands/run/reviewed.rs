//! What becomes of a run once its pull request is looked at: merged, closed or open still.

use std::path::Path;

use yw_client::api::{RunReviewEnd, RunSettlementRequest};
use yw_domain::commit::CommitSha;
use yw_domain::review::PrRef;
use yw_run::{PublicationAttempt, PublicationTarget, State, Step};
use yw_run_local::{CheckedPrStatus, GhForge, ObservedPull};

use super::super::journal::Journal;
use super::super::journal::record::{PendingCode, PendingNotice, PublicationPending, Record};
use super::super::report::{LastWord, ReportedWork, is_due, settle_in_turn};
use super::claims::review_identity;
use super::destination::GH;
use super::handoff::{self, label_pending};
use super::legacy_review;
use super::saved::{checkpoint, read};
use super::stepping::settle;
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// Whether all that is left of a run is that its pull request is merged or closed.
pub(super) fn waits_for_a_review(record: &Record) -> bool {
    matches!(record.progress.run.state(), State::WaitingForPerson(_))
        && ((record.publication.is_none() && record.standing.is_none())
            || handoff::handoffs_complete(record))
}

/// Settles the run in `journal` when its pull request was merged or closed, and tells the server. A
/// run that a process has in hand, or whose pull request one looks at, is left to it.
pub(super) async fn settle_a_review(journal: &Journal, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let key = journal.key();
    let unheld = |error: std::io::Error| {
        Failure::config(
            "run_lock",
            format!("The lock of run {key} cannot be used: {error}."),
        )
    };
    let Some(_turn) = journal.look().map_err(unheld)? else {
        return Ok(());
    };
    let seen = Seen::of(&read(journal, key)?);
    let Some(driving) = settle_in_turn(journal).await.map_err(unheld)? else {
        return Ok(());
    };
    let mut record = read(journal, key)?;
    if let Some(seen) = seen {
        seen.settle(&connection, journal, &mut record).await?;
    }
    if is_due(journal, &record) {
        ReportedWork::new(&connection, journal, driving).finish(LastWord::USUAL);
    }
    Ok(())
}

/// The pull request of a run that waits for its review, as GitHub shows it.
pub(super) struct Seen {
    pull: PrRef,
    /// The publication the run was written down with when it was looked at.
    publication: Option<PublicationAttempt>,
    /// The publication it is of, and how it stands; or why that could not be seen.
    shown: Result<(PublicationAttempt, ObservedPull), PendingNotice>,
}

impl Seen {
    /// Looks at the pull request of a run that only waits for its review; none for any other run.
    /// That can take as long as GitHub does, and it changes nothing, so nobody has to hold the run
    /// meanwhile.
    pub(super) fn of(record: &Record) -> Option<Self> {
        let State::WaitingForPerson(pull) = record.progress.run.state() else {
            return None;
        };
        waits_for_a_review(record)
            .then(|| Self::at(record, pull))
            .flatten()
    }

    /// Looks at `pull`; none while its publication is not finished.
    fn at(record: &Record, pull: &PrRef) -> Option<Self> {
        let shown = match &record.publication {
            Some(attempt) if handoff::handoffs_complete(record) => {
                GhForge::new(Path::new(GH), &record.checkout)
                    .checked_pull(&attempt.target, pull)
                    .map(|observed| (attempt.clone(), observed))
                    .map_err(|error| PendingNotice::forge(&error, PendingCode::StatusRead))
            }
            Some(_) => return None,
            None => legacy_review::observe(record, pull),
        };
        Some(Self {
            pull: pull.clone(),
            publication: record.publication.clone(),
            shown,
        })
    }

    /// Settles by it the run that this process holds, unless the run went on since it was looked at.
    pub(super) async fn settle(
        self,
        connection: &Connection,
        journal: &Journal,
        record: &mut Record,
    ) -> Result<(), Failure> {
        let is_same = matches!(record.progress.run.state(), State::WaitingForPerson(pull) if *pull == self.pull)
            && record.publication == self.publication;
        if is_same && waits_for_a_review(record) {
            settle_by(connection, journal, record, &self.pull, self.shown).await?;
        }
        Ok(())
    }
}

/// Looks at `pull`, the pull request of the run this process holds, and settles the run by it.
pub(super) async fn reconcile_review(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    pull: &PrRef,
) -> Result<(), Failure> {
    match Seen::at(record, pull) {
        Some(seen) => settle_by(connection, journal, record, pull, seen.shown).await,
        None => Ok(()),
    }
}

async fn settle_by(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    pull: &PrRef,
    shown: Result<(PublicationAttempt, ObservedPull), PendingNotice>,
) -> Result<(), Failure> {
    match shown {
        Ok((attempt, observed)) => {
            if record.publication.is_none() {
                record.publication = Some(attempt);
                record.acknowledged.insert(record.item());
                checkpoint(journal, record)?;
            }
            clear_status_read_failure(journal, record)?;
            if observed.status != CheckedPrStatus::Open {
                settle_claims(connection, journal, record, pull, &observed).await?;
            }
        }
        Err(notice) if record.status_read_failure != Some(notice) => {
            record.status_read_failure = Some(notice);
            journal.note(if notice.code == PendingCode::LegacyEvidenceMissing {
                "legacy_publication_evidence_missing"
            } else {
                "pull_request_status_unavailable"
            });
            checkpoint(journal, record)?;
        }
        Err(_) => {}
    }
    Ok(())
}

fn clear_status_read_failure(journal: &Journal, record: &mut Record) -> Result<(), Failure> {
    let clear_legacy = record
        .pending
        .as_ref()
        .is_some_and(|pending| pending.notice().code == PendingCode::StatusRead);
    if record.status_read_failure.take().is_some() || clear_legacy {
        if clear_legacy {
            record.pending = None;
        }
        checkpoint(journal, record)?;
    }
    Ok(())
}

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

/// What is told of the merge of `pull` at the commit `merged`, by the `attempt` that the run came to. Of
/// work that it only began from it has nothing to vouch for.
pub(super) fn evidence_of(
    attempt: &PublicationAttempt,
    pull: &PrRef,
    merged: &CommitSha,
) -> String {
    if attempt.published_in().is_some() {
        return merge_evidence(&attempt.target, pull, merged);
    }
    format!(
        "Pull request {pull} merged. Run {} began in it and published nothing there, so it \
         vouches for none of this work.",
        attempt.target.run.as_str(),
    )
}

async fn settle_claims(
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
            base: attempt.target.base.clone(),
            merged_at,
            evidence: evidence_of(attempt, pull, &observed.head),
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
        if record.settled.contains(&item) {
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
#[path = "reviewed_tests.rs"]
mod tests;
