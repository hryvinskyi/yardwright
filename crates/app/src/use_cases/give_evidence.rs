//! Evidence given on an item: what was verified, where, with what result.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::event::{EventKind, EvidenceGiven};
use yw_domain::ids::{ItemId, MemberId};
use yw_domain::item::{Evidence, EvidenceDigest, ItemError, ItemStatus};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::evidence::digest_of;
use crate::ports::{Clock, EventNotifier, Store};
use crate::records::GivenEvidence;
use crate::work::Work;

/// Evidence for a done item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GiveEvidenceInput {
    /// The item.
    pub item: ItemId,
    /// The evidence.
    pub evidence: Evidence,
}

/// Whether evidence was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvidenceTaken {
    /// Whether new evidence or the first human attestation of run evidence was recorded.
    pub recorded: bool,
}

/// Gives evidence to an item whose claim was completed before it was checked, as a merge
/// completes one before its work is verified. Evidence for a claimed item goes with its
/// completion; an open or dropped item takes none.
pub struct GiveEvidence {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl GiveEvidence {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Takes the evidence.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item;
    /// [`AppError::Item`] for an item that is not done; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: GiveEvidenceInput,
    ) -> Result<EvidenceTaken, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let status = work.aggregate(input.item).await?.state().status;
        if status != ItemStatus::Done {
            return Err(ItemError::EvidenceNotAccepted { status }.into());
        }
        let recorded =
            take_evidence(&mut work, input.item, &input.evidence, actor.member, now).await?;
        work.commit(&*self.notifier).await?;
        Ok(EvidenceTaken { recorded })
    }
}

/// Takes evidence on an item inside the work unit and answers whether it was recorded as given.
/// The first human attestation is recorded even when the item already holds the same text from a
/// run. Evidence already attested by a person is skipped.
pub(crate) async fn take_evidence(
    work: &mut Work,
    id: ItemId,
    evidence: &Evidence,
    by: MemberId,
    now: OffsetDateTime,
) -> Result<bool, AppError> {
    record_evidence(work, id, evidence, by, now, false).await
}

/// Takes a run's checks as local evidence without authorizing tracker actions.
pub(crate) async fn take_run_checks(
    work: &mut Work,
    id: ItemId,
    evidence: &Evidence,
    by: MemberId,
    now: OffsetDateTime,
) -> Result<bool, AppError> {
    record_evidence(work, id, evidence, by, now, true).await
}

async fn record_evidence(
    work: &mut Work,
    id: ItemId,
    evidence: &Evidence,
    by: MemberId,
    now: OffsetDateTime,
    run_checks: bool,
) -> Result<bool, AppError> {
    let mut item = work.aggregate(id).await?;
    let digest = digest_of(evidence)?;
    let mut events = if run_checks {
        item.add_run_checks(digest.clone(), by)?
    } else {
        item.add_evidence(evidence, digest.clone(), by, now)?
    };
    let confirming_run_checks =
        events.is_empty() && !run_checks && latest_was_run_checks(work, id, &digest).await?;
    if events.is_empty() && !confirming_run_checks {
        return Ok(false);
    }
    let project = work.project_id();
    let given = GivenEvidence {
        item: id,
        by,
        at: now,
        text: evidence.clone(),
        digest,
    };
    if confirming_run_checks {
        work.attest_evidence(project, &given).await?;
        events.push(EventKind::EvidenceGiven(EvidenceGiven {
            item: id,
            by,
            digest: given.digest,
            run_checks: false,
        }));
    } else {
        work.insert_evidence(project, &given).await?;
    }
    work.save_item(&item, now, events).await?;
    Ok(true)
}

/// Existing rows are deduplicated by text. Their retained evidence events distinguish
/// local checks from a human attestation.
async fn latest_was_run_checks(
    work: &mut Work,
    item: ItemId,
    digest: &EvidenceDigest,
) -> Result<bool, AppError> {
    const PAGE: usize = 100;
    let project = work.project_id();
    let mut before = None;
    loop {
        let events = work.item_events(project, item, before, PAGE).await?;
        if let Some(run_checks) = events
            .iter()
            .find_map(|event| run_checks_of(&event.kind, digest))
        {
            return Ok(run_checks);
        }
        if events.len() < PAGE {
            return Ok(false);
        }
        before = events.last().map(|event| event.id);
    }
}

fn run_checks_of(event: &EventKind, digest: &EvidenceDigest) -> Option<bool> {
    let EventKind::EvidenceGiven(given) = event else {
        return None;
    };
    (&given.digest == digest).then_some(given.run_checks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_matching_evidence_event_establishes_its_origin() {
        let wanted = EvidenceDigest::parse(&"1".repeat(64)).unwrap();
        let unrelated = EvidenceDigest::parse(&"2".repeat(64)).unwrap();
        for (digest, run_checks, expected) in [
            (unrelated, true, None),
            (wanted.clone(), true, Some(true)),
            (wanted.clone(), false, Some(false)),
        ] {
            let event = EventKind::EvidenceGiven(EvidenceGiven {
                item: ItemId(1),
                by: MemberId(1),
                digest,
                run_checks,
            });
            assert_eq!(run_checks_of(&event, &wanted), expected);
        }
    }
}
