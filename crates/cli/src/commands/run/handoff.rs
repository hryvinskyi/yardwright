//! The hand-off of a run's open pull request to people: its review on every claim, its label and its
//! text.

use yw_client::api::RunReviewRequest;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_run::PublicationTarget;
use yw_run_local::GhForge;

use super::super::journal::Journal;
use super::super::journal::record::{LinkedClaim, PendingCode, Record};
use super::claims::{managed_owner, review_identity};
use super::publication::{by_its_base_now, pending, pending_forge};
use super::saved::checkpoint;
use crate::context::Connection;
use crate::failure::Failure;

pub(super) fn handoffs_complete(record: &Record) -> bool {
    record.publication.as_ref().is_some_and(|attempt| {
        let mut items = attempt.target.items.iter();
        attempt.shown_in().is_some()
            && items.all(|item| record.acknowledged.contains(item) || !has_its_work(record, *item))
    })
}

/// Whether the claim on `item` waits for the pull request of the run in `record`, or is to. Before the run
/// published anything there, only that on its own item does: nothing of the others is in it.
pub(super) fn has_its_work(record: &Record, item: ItemId) -> bool {
    item == record.item() || record.is_published() || record.acknowledged.contains(&item)
}

pub(super) fn label_pending(record: &Record) -> bool {
    !record.labeled
        && label(record).is_some()
        && record.in_a_pull().is_some()
        && record.opened_its_pull()
}

fn label(record: &Record) -> Option<&str> {
    record.policy.as_ref()?.settings.labels.pr.as_deref()
}

pub(super) fn clear_handoff_pending(record: &mut Record) -> bool {
    if handoffs_complete(record)
        && !label_pending(record)
        && record.pending.as_ref().is_some_and(|pending| {
            !matches!(
                pending.notice().code,
                PendingCode::MergeReportPending
                    | PendingCode::SettlementIncomplete
                    | PendingCode::StatusRead
            )
        })
    {
        record.pending = None;
        return true;
    }
    false
}

pub(super) async fn handoff(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    forge: &GhForge,
) -> Result<(), Failure> {
    let Some(attempt) = record.publication.clone() else {
        return Ok(());
    };
    let Some(pull) = attempt.shown_in().cloned() else {
        return Ok(());
    };
    renew_text(journal, record, forge, &pull)?;
    if handoffs_complete(record) && !label_pending(record) {
        if clear_handoff_pending(record) {
            checkpoint(journal, record)?;
        }
        return Ok(());
    }
    let look = |target: &PublicationTarget| forge.checked_state(target, &pull);
    match by_its_base_now(&attempt.target, look) {
        Ok((_, goes)) => record.apart.base = Some(goes.base),
        Err(error) => return pending_forge(journal, record, error),
    }
    for link in record
        .primary
        .clone()
        .into_iter()
        .chain(record.related.clone())
    {
        if record.acknowledged.contains(&link.item) || !has_its_work(record, link.item) {
            continue;
        }
        let run = managed_owner(record, link.item);
        match review_claim(connection, &link, &pull, &attempt.target.branch, run).await {
            Ok(()) => {
                record.acknowledged.insert(link.item);
                clear_handoff_pending(record);
                checkpoint(journal, record)?;
            }
            Err(error) => {
                journal.note(&format!("review_handoff_refused {}", error.code));
                pending(
                    journal,
                    record,
                    format!(
                        "the review for #{} is pending: {}",
                        link.item, error.message
                    ),
                )?;
            }
        }
    }
    if label_pending(record)
        && let Some(label) = label(record)
    {
        match forge.add_pr_label(&pull, label) {
            Ok(()) => {
                record.labeled = true;
                clear_handoff_pending(record);
                checkpoint(journal, record)?;
            }
            Err(error) => {
                pending_forge(journal, record, error)?;
            }
        }
    }
    Ok(())
}

/// Gives the pull request the text of the commit it holds now, where it still has the text of an
/// earlier one.
fn renew_text(
    journal: &Journal,
    record: &mut Record,
    forge: &GhForge,
    pull: &PrRef,
) -> Result<(), Failure> {
    let Some(target) = due_text(record) else {
        return Ok(());
    };
    if let Err(error) = forge.renew_text(pull, &record.text_of, target) {
        tracing::debug!(%error, "the pull request keeps the text of an earlier commit");
        journal.note("pull_request_text_unchanged");
        return Ok(());
    }
    record.text_of.clear();
    checkpoint(journal, record)
}

/// The publication by which the text of the pull request is due to be written anew: one of the run, as
/// it writes over no text of others.
pub(super) fn due_text(record: &Record) -> Option<&PublicationTarget> {
    let attempt = record.publication.as_ref()?;
    let is_due = !record.text_of.is_empty() && attempt.published_in().is_some();
    is_due.then_some(&attempt.target)
}

/// Has the claim of `link`, which `run` owns when one is named, wait in review with `pull`.
pub(super) async fn review_claim(
    connection: &Connection,
    link: &LinkedClaim,
    pull: &PrRef,
    branch: &BranchName,
    run: Option<&str>,
) -> Result<(), Failure> {
    let request = RunReviewRequest {
        identity: review_identity(link, pull),
        run: run.map(str::to_owned),
        head: branch.clone(),
    };
    let answer = connection
        .client
        .record_run_review(link.item, &request)
        .await
        .map_err(|error| connection.failed(error))?;
    if !answer.acknowledged {
        return Err(Failure::refused(
            "run_review_changed",
            "The original handoff could not be confirmed.",
        ));
    }
    Ok(())
}
