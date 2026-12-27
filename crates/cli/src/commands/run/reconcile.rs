//! Explicitly verify an event for each issue linked to a run's recorded pull request.

mod receipts;
mod verifier;

use yw_client::api::TrackerLabelRequest;
use yw_client::private_file::Principal;
use yw_domain::ids::ItemId;
use yw_domain::item::ExternalRef;
use yw_domain::tracker::{
    IssueLabel, IssueNumber, LabelEvent, LabelRun, TrackerRepo, issue_number,
};
use yw_run::{PublicationPhase, RunKey};
use yw_run_local::{LabelFacts, LabelVerifier};

use self::receipts::{Receipt, Receipts};
use super::journal::Journal;
use super::journal::envelope::Unread;
use super::journal::record::Record;
use super::report::settle_in_turn;
use crate::context::{Connection, Context};
use crate::failure::Failure;

pub(super) async fn run(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let principal = Principal::from_env(&|name| ctx.var(name));
    let journal = Journal::of(connection.state.runs(), key, principal.clone());
    if let Some(newer) = journal.newer() {
        return Err(newer.refusal());
    }
    let _locked = settle_in_turn(&journal)
        .await
        .map_err(receipts::failure)?
        .ok_or_else(|| {
            Failure::refused(
                "run_at_work",
                format!("Run {key} is locked by another process."),
            )
        })?;
    let mut record = journal.read().map_err(|unread| match unread {
        Unread::Newer(newer) => newer.refusal(),
        Unread::Broken(error) => Failure::config(
            "unreadable_run",
            format!("Run {key} cannot be read: {error}"),
        ),
    })?;
    let Some(policy) = &record.policy else {
        println!("Run {key} has no saved issue label policy.");
        return Ok(());
    };
    let labels = &policy.settings.labels;
    if labels.delivered.is_none() && labels.closed.is_none() {
        println!("Run {key} has no opted-in issue labels.");
        return Ok(());
    }
    let Some(attempt) = &record.publication else {
        println!("Run {key} issue labels are pending a recorded pull request.");
        return Ok(());
    };
    let PublicationPhase::Found { pull, .. } = &attempt.phase else {
        println!("Run {key} issue labels are pending a confirmed pull request.");
        return Ok(());
    };
    if attempt.target.run != *key
        || record.progress.run.key() != key
        || pull.repo_path() != attempt.target.repository
        || !matches!(attempt.target.head.as_str().len(), 40 | 64)
    {
        return Err(Failure::refused(
            "run_publication_mismatch",
            format!("Run {key} has inconsistent publication facts."),
        ));
    }
    // A claim can precede the tracker opening its issue. Once learned, its reference is fixed.
    for &item in &attempt.target.items {
        let Some(link) = record
            .primary
            .iter_mut()
            .chain(&mut record.related)
            .find(|link| link.item == item && link.issue.is_none())
        else {
            continue;
        };
        let Ok(current) = connection.client.item(item).await else {
            continue;
        };
        if current.item.id == item
            && let Some(reference) = current.item.external_ref
            && issue_number(&reference).is_some()
        {
            link.issue = Some(reference);
            journal.write(&record).map_err(receipts::failure)?;
        }
    }
    let run = LabelRun::parse(key.as_str())
        .map_err(|error| Failure::config("invalid_run", error.to_string()))?;
    let mut receipts = Receipts::read(journal.records(), principal)?;
    for (event, label, verifier) in [
        (
            LabelEvent::Delivered,
            labels.delivered.as_ref(),
            labels.delivered_verifier.as_ref(),
        ),
        (
            LabelEvent::Closed,
            labels.closed.as_ref(),
            labels.closed_verifier.as_ref(),
        ),
    ] {
        let Some(label) = label else { continue };
        for &item in &attempt.target.items {
            let Some((repo, number)) = issue(&record, item) else {
                pending(
                    item,
                    event,
                    "the journal has no tracked issue for this item",
                );
                continue;
            };
            let facts = LabelFacts {
                item,
                repo,
                number,
                run: run.clone(),
                pr: pull.clone(),
                checked_sha: attempt.target.head.clone(),
                event,
            };
            let filing = Filing {
                connection: &connection,
                journal: &journal,
                record: &record,
            };
            filing.one(&mut receipts, label, verifier, facts).await?;
        }
    }
    Ok(())
}

fn issue(record: &Record, item: ItemId) -> Option<(TrackerRepo, IssueNumber)> {
    let reference = record
        .primary
        .iter()
        .chain(&record.related)
        .find(|link| link.item == item)?
        .issue
        .as_ref()?;
    named_issue(reference)
}

/// The issue on GitHub that `reference` names; none for a reference to something else.
pub(super) fn named_issue(reference: &ExternalRef) -> Option<(TrackerRepo, IssueNumber)> {
    let (repo, _) = reference.value().split_once('#')?;
    let repo = TrackerRepo::parse(repo)
        .ok()
        .filter(|repo| repo.names(reference))?;
    Some((repo, issue_number(reference)?))
}

struct Filing<'a> {
    connection: &'a Connection,
    journal: &'a Journal,
    record: &'a Record,
}

impl Filing<'_> {
    async fn one(
        &self,
        receipts: &mut Receipts,
        label: &IssueLabel,
        verifier: Option<&LabelVerifier>,
        facts: LabelFacts,
    ) -> Result<(), Failure> {
        let item = facts.item;
        let event = facts.event;
        let key = format!("{item}/{}", event.key());
        let mut receipt = if let Some(known) = receipts.get(&key) {
            if known.facts != facts || known.label != *label {
                pending(item, event, "the recorded issue label facts have changed");
                return Ok(());
            }
            if let Some(id) = known.action {
                println!(
                    "#{item} {} label already filed as tracker action {id}.",
                    event.key()
                );
                return Ok(());
            }
            known.clone()
        } else {
            let Some(verifier) = verifier else {
                pending(item, event, "no verifier was pinned for this event");
                return Ok(());
            };
            let event_ref = match verifier::proof(self.record, verifier, &facts) {
                Ok(proof) => proof,
                Err(reason) => {
                    pending(item, event, &reason);
                    return Ok(());
                }
            };
            let receipt = Receipt {
                facts,
                label: label.clone(),
                event_ref,
                action: None,
            };
            receipts.save(key.clone(), receipt.clone())?;
            receipt
        };
        let facts = &receipt.facts;
        let answer = match self
            .connection
            .client
            .file_tracker_label(&TrackerLabelRequest {
                item: item.get(),
                repo: facts.repo.as_str().to_owned(),
                number: facts.number.get(),
                pr: facts.pr.to_string(),
                checked_sha: facts.checked_sha.to_string(),
                run: facts.run.as_str().to_owned(),
                event,
                event_ref: receipt.event_ref.as_str().to_owned(),
                label: label.as_str().to_owned(),
            })
            .await
        {
            Ok(answer) => answer,
            Err(error) => {
                pending(item, event, &self.connection.failed(error).message);
                return Ok(());
            }
        };
        let reference = facts.repo.issue(facts.number).to_string();
        if answer.action.id == 0
            || answer.action.kind != "add_issue_label"
            || !answer.action.item.as_ref().is_some_and(|known| {
                known.id == item.get() && known.reference.as_deref() == Some(reference.as_str())
            })
        {
            pending(
                item,
                event,
                "the server response did not identify this issue label action",
            );
            return Ok(());
        }
        let id = answer.action.id;
        receipt.action = Some(id);
        receipts.save(key, receipt)?;
        self.journal.note(&format!(
            "#{item} {} label filed as tracker action {id}",
            event.key()
        ));
        println!(
            "#{item} {} label filed as tracker action {id}.",
            event.key()
        );
        Ok(())
    }
}

fn pending(item: ItemId, event: LabelEvent, reason: &str) {
    println!("#{item} {} label pending: {reason}.", event.key());
}
