//! What becomes of a run once its pull request is looked at: merged, closed or open still.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use yw_client::api::{RunReviewEnd, RunSettlementRequest};
use yw_domain::commit::CommitSha;
use yw_domain::review::PrRef;
use yw_run::{PublicationAttempt, PublicationTarget, State, Step};
use yw_run_local::{CheckedPrStatus, GhForge, ObservedPull, Trees};

use super::super::journal::Journal;
use super::super::journal::record::{
    PendingCode, PendingNotice, PublicationPending, Record, SeenApart,
};
use super::super::report::{LastWord, ReportedWork, is_due, settle_in_turn};
use super::claims::review_identity;
use super::destination::GH;
use super::handoff::{self, label_pending};
use super::kept_back::KeptBack;
use super::layout::run_trees;
use super::legacy_review;
use super::open_pull::not_brought_back;
use super::publication::{by_its_base_now, forge_failure};
use super::saved::{checkpoint, read};
use super::stepping::settle;
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// How long it may take to see whose commit a pull request shows.
const LOOK: Duration = Duration::from_secs(60);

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
    let seen = Seen::of(&read(journal, key)?, journal);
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
    shown: Result<Shown, PendingNotice>,
}

/// A publication, how its pull request stands, and how that went apart from the run.
type Shown = (PublicationAttempt, ObservedPull, SeenApart);

impl Seen {
    /// Looks at the pull request of a run that only waits for its review; none for any other run.
    /// That can take as long as GitHub does, and it changes nothing, so nobody has to hold the run
    /// meanwhile.
    pub(super) fn of(record: &Record, journal: &Journal) -> Option<Self> {
        let State::WaitingForPerson(pull) = record.progress.run.state() else {
            return None;
        };
        waits_for_a_review(record)
            .then(|| Self::at(record, journal, pull))
            .flatten()
    }

    /// Looks at `pull`; none while its publication is not finished.
    fn at(record: &Record, journal: &Journal, pull: &PrRef) -> Option<Self> {
        let shown = match &record.publication {
            Some(attempt) if handoff::handoffs_complete(record) => {
                let forge = GhForge::new(Path::new(GH), &record.checkout);
                let look = |target: &PublicationTarget| forge.checked_pull(target, pull);
                by_its_base_now(&attempt.target, look)
                    .map(|(observed, goes)| {
                        let apart = apart(record, journal, &forge, &observed, goes);
                        (attempt.clone(), observed, apart)
                    })
                    .map_err(|error| PendingNotice::forge(&error, PendingCode::StatusRead))
            }
            Some(_) => return None,
            None => legacy_review::observe(record, pull)
                .map(|(attempt, observed)| (attempt, observed, SeenApart::default())),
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
    match Seen::at(record, journal, pull) {
        Some(seen) => settle_by(connection, journal, record, pull, seen.shown).await,
        None => Ok(()),
    }
}

/// How the `observed` pull request of the run in `record` went apart from it. `goes` is the publication with
/// the base that it has on the forge.
fn apart(
    record: &Record,
    journal: &Journal,
    forge: &GhForge,
    observed: &ObservedPull,
    goes: PublicationTarget,
) -> SeenApart {
    let with_base = record.ci.as_ref().and_then(|ci| ci.with_base.as_ref());
    let is_known = observed.head == goes.head || with_base == Some(&observed.head);
    let is_of_others = !is_known
        && match is_the_forges_merge(record, forge, observed, &goes) {
            Ok(is_the_forges) => !is_the_forges,
            Err(error) => {
                tracing::debug!(
                    code = error.code,
                    "whose commit the pull request shows could not be read"
                );
                false
            }
        };
    let is_moved = record.publication.as_ref();
    let is_moved = is_moved.is_some_and(|attempt| attempt.target.base != goes.base);
    let kept = KeptBack::of(record, &observed.head, journal, &to_look(record));
    let kept = kept.unwrap_or_else(|error| {
        tracing::debug!(
            code = error.code,
            "whether the run can go back could not be read"
        );
        None
    });
    SeenApart {
        without_files: !is_of_others
            && !is_moved
            && kept.as_ref().is_some_and(KeptBack::is_of_files),
        base: is_moved.then_some(goes.base),
        head: (is_of_others || kept.is_some()).then(|| observed.head.clone()),
    }
}

/// The trees of the run in `record`, for a look that ends after a while.
fn to_look(record: &Record) -> Trees {
    run_trees(record).with_budget(Instant::now() + LOOK, Arc::default())
}

/// Whether the commit that the pull request shows is what the forge made of the run's work and its base.
fn is_the_forges_merge(
    record: &Record,
    forge: &GhForge,
    observed: &ObservedPull,
    goes: &PublicationTarget,
) -> Result<bool, Failure> {
    let brought = forge
        .base_merged_by(goes, &observed.head)
        .map_err(forge_failure)?;
    let (Some(brought), Some(policy)) = (brought, &record.policy) else {
        return Ok(false);
    };
    let trees = to_look(record);
    let base = trees
        .beside(&policy.settings.base, &goes.base)
        .map_err(not_brought_back)?;
    trees
        .is_plain_merge(&base, goes, &observed.head, &brought)
        .map_err(not_brought_back)
}

async fn settle_by(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    pull: &PrRef,
    shown: Result<Shown, PendingNotice>,
) -> Result<(), Failure> {
    match shown {
        Ok((attempt, observed, apart)) => {
            if record.publication.is_none() {
                record.publication = Some(attempt);
                record.acknowledged.insert(record.item());
                checkpoint(journal, record)?;
            }
            clear_status_read_failure(journal, record)?;
            if record.apart != apart {
                record.apart = apart;
                checkpoint(journal, record)?;
            }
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
#[path = "reviewed_tests.rs"]
mod tests;
