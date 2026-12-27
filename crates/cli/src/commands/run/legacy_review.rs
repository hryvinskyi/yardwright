//! Recovers a waiting run only when its saved handoff and checked pull request still agree.

use std::path::Path;

use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_run::{Decision, PublicationAttempt, PublicationPhase, PublicationTarget};
use yw_run_local::{GhForge, ObservedPull, Trees};

use super::super::journal::record::{PendingCode, PendingNotice, Record};
use super::destination::GH;
use super::layout::runs_root;

pub(super) fn observe(
    record: &Record,
    pull: &PrRef,
) -> Result<(PublicationAttempt, ObservedPull), PendingNotice> {
    let incomplete = PendingNotice::new(PendingCode::LegacyEvidenceMissing);
    let run = &record.progress.run;
    let (Some(place), Some(policy), Some(head), Some(checks), Some(review), Some(primary)) = (
        run.workplace(),
        &record.policy,
        run.checked_head(),
        run.checks(),
        run.review(),
        &record.primary,
    ) else {
        return Err(incomplete);
    };
    if !record.told
        || primary.item != record.item()
        || record
            .related
            .iter()
            .any(|link| !record.acknowledged.contains(&link.item))
        || !matches!(head.as_str().len(), 40 | 64)
        || checks.all().is_empty()
        || !checks.passed()
        || review.decision() != Decision::Approve
    {
        return Err(incomplete);
    }
    let forge_failure = |error| PendingNotice::forge(&error, PendingCode::StatusRead);
    let trees = Trees::new(&record.checkout, &runs_root(&record.checkout));
    let forge =
        GhForge::for_base(Path::new(GH), &trees, &policy.settings.base).map_err(forge_failure)?;
    let (repository, base) = forge.target().map_err(forge_failure)?;
    if pull.repo_path() != repository {
        return Err(incomplete);
    }
    let target = PublicationTarget {
        run: run.key().clone(),
        repository: repository.to_owned(),
        base: BranchName::parse(base).map_err(|_| incomplete)?,
        branch: place.branch.clone(),
        head: head.clone(),
        items: std::iter::once(primary.item)
            .chain(record.related.iter().map(|link| link.item))
            .collect(),
        issues: Vec::new(),
        checks: checks.all().len(),
        unreviewed: false,
        account: None,
        story: None,
    };
    let observed = forge.checked_pull(&target, pull).map_err(forge_failure)?;
    let attempt = PublicationAttempt {
        target,
        phase: PublicationPhase::Found {
            pull: pull.clone(),
            created: false,
        },
    };
    Ok((attempt, observed))
}
