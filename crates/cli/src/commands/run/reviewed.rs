//! What becomes of a run once its pull request is looked at: merged, closed or open still.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_run::{PublicationAttempt, PublicationTarget, State};
use yw_run_local::{CheckedPrStatus, GhForge, ObservedPull, Trees};

use super::super::journal::Journal;
use super::super::journal::record::{PendingCode, PendingNotice, Policy, Record, SeenApart};
use super::super::report::{LastWord, ReportedWork, is_due, settle_in_turn};
use super::destination::GH;
use super::forges_merge::is_the_forges_merge;
use super::handoff;
use super::kept_back::KeptBack;
use super::layout::run_trees;
use super::legacy_review;
use super::publication::by_its_base_now;
use super::saved::{checkpoint, read};
use super::settled_claims::settle_claims;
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
                        let apart = apart(record, journal, &forge, &observed, goes.base);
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

/// How the `observed` pull request of the run in `record`, which goes into `base` on the forge, went apart from
/// it.
fn apart(
    record: &Record,
    journal: &Journal,
    forge: &GhForge,
    observed: &ObservedPull,
    base: BranchName,
) -> SeenApart {
    let Some((target, _)) = record.in_a_pull() else {
        return SeenApart::default();
    };
    let with_base = record.ci.as_ref().and_then(|ci| ci.with_base.as_ref());
    let is_known = observed.head == target.head || with_base == Some(&observed.head);
    let is_the_forges = |policy: &Policy| {
        let before = &policy.settings.base;
        let looks = to_look(record);
        is_the_forges_merge(&looks, forge, before, target, &base, &observed.head)
    };
    let is_of_others = !is_known
        && match record.policy.as_ref().map_or(Ok(false), is_the_forges) {
            Ok(is_the_forges) => !is_the_forges,
            Err(error) => {
                tracing::debug!(
                    code = error.code,
                    "whose commit the pull request shows could not be read"
                );
                false
            }
        };
    let looks = to_look(record);
    let kept = KeptBack::of(record, &base, &observed.head, journal, &looks);
    let kept = kept.unwrap_or_else(|error| {
        tracing::debug!(
            code = error.code,
            "whether the run can go back could not be read"
        );
        None
    });
    let is_of_files = kept.as_ref().is_some_and(KeptBack::is_of_files);
    let is_at_the_commit = is_of_others || kept.as_ref().is_some_and(KeptBack::is_of_the_commit);
    SeenApart {
        without_files: !is_of_others && is_of_files,
        base: Some(base).filter(|base| *base != target.base),
        head: is_at_the_commit.then(|| observed.head.clone()),
    }
}

/// The trees of the run in `record`, for a look that ends after a while.
fn to_look(record: &Record) -> Trees {
    run_trees(record).with_budget(Instant::now() + LOOK, Arc::default())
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
