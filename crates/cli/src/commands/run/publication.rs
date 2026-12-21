use yw_client::api::{RunReviewEnd, RunReviewIdentity, RunReviewRequest, RunSettlementRequest};
use yw_domain::review::PrRef;
use yw_run::{PrState, PublicationAttempt, PublicationPhase, PublicationTarget, Step};

use super::super::journal::{PendingCode, PendingNotice, PublicationPending};
use super::*;
use yw_client::api::{Claim, ItemDetail};

pub(super) fn linked(detail: ItemDetail, claim: Claim) -> LinkedClaim {
    LinkedClaim {
        item: detail.item.id,
        issue: detail.item.external_ref,
        claimed_at: claim.claimed_at,
    }
}

pub(super) fn issue_numbers(
    record: &Record,
    required: bool,
    repository: &str,
) -> Result<Vec<u64>, Failure> {
    let mut numbers = BTreeSet::new();
    for (item, reference) in record
        .primary
        .iter()
        .chain(&record.related)
        .map(|link| (link.item, link.issue.as_ref()))
    {
        let issue = reference
            .filter(|reference| reference.scheme() == "gh")
            .and_then(|reference| PrRef::parse(reference.value()).ok())
            .filter(|reference| reference.repo_path() == repository);
        if let Some(issue) = issue {
            numbers.insert(issue.number());
        } else if required {
            return Err(Failure::refused(
                "run_issue_required",
                format!(
                    "Work item #{item} needs a GitHub issue in {repository} for commit references."
                ),
            ));
        }
    }
    if required && record.primary.is_none() {
        return Err(Failure::refused(
            "run_issue_required",
            "The primary claim has no confirmed GitHub issue.",
        ));
    }
    Ok(numbers.into_iter().collect())
}

pub(super) fn issues_for_run(
    record: &Record,
    settings: &RunSettings,
    forge: &GhForge,
) -> Result<Vec<u64>, Failure> {
    let (repo, _) = forge.target().map_err(forge_failure)?;
    let issues = issue_numbers(record, settings.refs, repo)?;
    if settings.refs {
        for issue in &issues {
            forge.confirm_issue(*issue).map_err(forge_failure)?;
        }
    }
    Ok(issues)
}

fn belongs_to(claim: &Claim, link: &LinkedClaim, connection: &Connection) -> bool {
    claim.item == link.item
        && claim.holder == connection.me.member.handle
        && claim.claimed_at == link.claimed_at
}

pub(super) async fn verify_claims(connection: &Connection, record: &Record) -> Result<(), Failure> {
    if record.primary.is_none() {
        return Err(Failure::refused(
            "run_claim_changed",
            "The primary claim is unavailable.",
        ));
    }
    let status = connection
        .client
        .status()
        .await
        .map_err(|error| connection.failed(error))?;
    for link in record.primary.iter().chain(&record.related) {
        if !status
            .live
            .iter()
            .any(|held| belongs_to(&held.claim, link, connection))
        {
            return Err(Failure::refused(
                "run_claim_changed",
                format!(
                    "The recorded claim on work item #{} is unavailable.",
                    link.item
                ),
            ));
        }
    }
    Ok(())
}

pub(super) fn pending(
    journal: &Journal,
    record: &mut Record,
    reason: String,
) -> Result<(), Failure> {
    journal.note("publication_pending");
    record.pending = Some(PublicationPending::from_message(&reason));
    checkpoint(journal, record)
}

pub(super) fn pending_forge(
    journal: &Journal,
    record: &mut Record,
    error: yw_run::ForgeError,
) -> Result<(), Failure> {
    journal.note("publication_pending");
    record.pending = Some(PublicationPending::Notice(PendingNotice::forge(
        &error,
        PendingCode::PublicationIncomplete,
    )));
    checkpoint(journal, record)
}

pub(super) fn intent(
    journal: &Journal,
    record: &mut Record,
    rounds: &Rounds<'_>,
    forge: &GhForge,
    issues: &[u64],
) -> Result<(), Failure> {
    let run = &record.progress.run.clone();
    let (Some(place), Some(head), Some(checks)) =
        (run.workplace(), run.checked_head(), run.checks())
    else {
        return Err(Failure::refused(
            "run_evidence_missing",
            "The checked commit and required evidence are unavailable.",
        ));
    };
    let (repository, base) = forge.target().map_err(forge_failure)?;
    let (stage, started) = begin_stage(journal, record, Stage::BeforePush)?;
    let spent = match rounds.before_publication(run, place, head) {
        Ok(spent) => {
            record.stage(StageEvent::Finished(
                stage.finished(started.elapsed(), StageResult::Passed),
            ));
            journal
                .write(record)
                .map_err(|error| unwritable(run.key(), &error))?;
            spent
        }
        Err((step, spent)) => {
            record.stage(StageEvent::Finished(
                stage.finished(started.elapsed(), StageResult::step(&step)),
            ));
            record.progress.run = stepped(run, step, spent);
            return checkpoint(journal, record);
        }
    };
    if run.limits().time_left(run.spent().plus(spent)).is_zero() {
        record.progress.run = stepped(run, limit_reached(Limit::Time), spent);
        return checkpoint(journal, record);
    }
    match rounds.publisher.prepare(place, &rounds.settings.base, head) {
        Ok(Some(onto)) => {
            record.progress.run = stepped(run, Step::Rebased(onto), spent);
        }
        Ok(None) => {
            let base = BranchName::parse(base)
                .map_err(|error| Failure::config("forge_target", sentence(&error.to_string())))?;
            let phase = match rounds
                .trees
                .remote_head(&rounds.settings.base, &place.branch)
            {
                Ok(None) => PublicationPhase::Push,
                // A branch present before the first checkpoint may already have a PR from
                // a prior process. Only reconcile its identity.
                Ok(Some(_)) => PublicationPhase::Create,
                Err(yw_run_local::TreeError::RemoteStopped) => {
                    record.progress.run = stepped(run, Step::Stopped, spent);
                    return checkpoint(journal, record);
                }
                Err(yw_run_local::TreeError::RemoteOutOfTime) => {
                    record.progress.run = stepped(run, limit_reached(Limit::Time), spent);
                    return checkpoint(journal, record);
                }
                Err(_) => {
                    return pending(
                        journal,
                        record,
                        "the push destination could not be read".to_owned(),
                    );
                }
            };
            record.publication = Some(PublicationAttempt {
                target: PublicationTarget {
                    run: run.key().clone(),
                    repository: repository.to_owned(),
                    base,
                    branch: place.branch.clone(),
                    head: head.clone(),
                    items: std::iter::once(record.item())
                        .chain(record.related.iter().map(|link| link.item))
                        .collect(),
                    issues: issues.to_vec(),
                    checks: checks.all().len(),
                },
                phase,
            });
            record.progress.run.record_stage_spent(spent);
        }
        Err(yw_run_local::PublishError::Tree(yw_run_local::TreeError::RemoteStopped)) => {
            record.progress.run = stepped(run, Step::Stopped, spent);
        }
        Err(yw_run_local::PublishError::Tree(yw_run_local::TreeError::RemoteOutOfTime)) => {
            record.progress.run = stepped(run, limit_reached(Limit::Time), spent);
        }
        Err(error) => {
            let reason = match error {
                yw_run_local::PublishError::Policy(_) => {
                    "the run policy changed or could not be verified"
                }
                yw_run_local::PublishError::Tree(error) => error.diagnostic(),
                yw_run_local::PublishError::Forge(_) => {
                    "the forge could not verify the publication"
                }
            };
            let step = Step::Failed(RunFailure::WorkChanged(reason.to_owned()));
            record.progress.run = stepped(run, step, spent);
        }
    }
    checkpoint(journal, record)
}

pub(super) async fn advance(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    trees: &Trees,
    forge: &GhForge,
    publisher: &Publisher<'_>,
    settings: &RunSettings,
) -> Result<(), Failure> {
    let (Some(attempt), Some(place)) = (
        record.publication.clone(),
        record.progress.run.workplace().cloned(),
    ) else {
        return Err(Failure::refused(
            "run_evidence_missing",
            "The publication intent is unavailable.",
        ));
    };
    let target = &attempt.target;
    if target.run != *record.progress.run.key()
        || target.branch != place.branch
        || record.progress.run.checked_head() != Some(&target.head)
    {
        return Err(Failure::refused(
            "run_evidence_changed",
            "The publication intent no longer matches the checked run.",
        ));
    }
    let remote = match trees.remote_head(&settings.base, &target.branch) {
        Ok(remote) => remote,
        Err(_) => {
            return pending(
                journal,
                record,
                "the push destination could not be read".to_owned(),
            );
        }
    };
    if remote.as_ref().is_some_and(|head| head != &target.head) {
        return pending(
            journal,
            record,
            "the destination branch has a different commit".to_owned(),
        );
    }
    match forge.find_checked(target) {
        Ok(Some(pull)) => {
            if remote.is_none()
                && !matches!(
                    forge.checked_state(target, &pull),
                    Ok(PrState::Closed | PrState::Merged)
                )
            {
                return pending(
                    journal,
                    record,
                    "the matching pull request has no confirmed remote head".to_owned(),
                );
            }
            return found(journal, record, pull, false);
        }
        Ok(None) => {}
        Err(error) => return pending_forge(journal, record, error),
    }
    if attempt.phase == PublicationPhase::Create {
        return pending(journal, record, "creation is uncertain and no matching pull request is visible; check the forge and resume".to_owned());
    }
    if let Err(failure) = verify_claims(connection, record).await {
        return pending(journal, record, failure.message);
    }
    if remote.is_none() {
        if attempt.phase == PublicationPhase::RetryCreate {
            return pending(
                journal,
                record,
                "the pushed branch disappeared before creation could be retried".to_owned(),
            );
        }
        match publisher.push_checked(&place, &settings.base, &target.head) {
            Ok(Some(base)) => {
                record.progress.run = settle(&record.progress.run, Step::Rebased(base));
                record.publication = None;
                record.pending = None;
                journal.note("the remote base moved before the first push, so checks and review are required again");
                return checkpoint(journal, record);
            }
            Ok(None) => {}
            Err(error) => {
                tracing::debug!(error = %error, "the publication push could not be confirmed");
                let why = match error {
                    yw_run_local::PublishError::Policy(why) => why,
                    _ => "the push could not be confirmed; check the remote branch and resume"
                        .to_owned(),
                };
                return pending(journal, record, why);
            }
        }
        if !matches!(trees.remote_head(&settings.base, &target.branch), Ok(Some(head)) if head == target.head)
        {
            return pending(
                journal,
                record,
                "the pushed commit could not be confirmed".to_owned(),
            );
        }
    }
    if let Err(error) = publisher.require_current(&place, &target.head) {
        tracing::debug!(error = %error, "the current run policy or tree differs from the publication");
        return pending(
            journal,
            record,
            "the local policy or tree changed after publication started".to_owned(),
        );
    }
    if let Some(attempt) = &mut record.publication {
        attempt.phase = PublicationPhase::Create;
    }
    checkpoint(journal, record)?;
    match forge.open_checked(target) {
        Ok(pull) => found(journal, record, pull, true),
        Err(error @ yw_run::ForgeError::CreateRefused { .. }) => {
            if let Some(attempt) = &mut record.publication {
                attempt.phase = PublicationPhase::RetryCreate;
            }
            pending_forge(journal, record, error)
        }
        Err(error) => match forge.find_checked(target) {
            Ok(Some(pull)) => found(journal, record, pull, false),
            Err(reconcile @ yw_run::ForgeError::RetryAfter { .. }) => {
                pending_forge(journal, record, reconcile)
            }
            _ => pending(journal, record, format!("creation is uncertain: {error}")),
        },
    }
}

fn found(
    journal: &Journal,
    record: &mut Record,
    pull: PrRef,
    created: bool,
) -> Result<(), Failure> {
    if let Some(attempt) = &mut record.publication {
        attempt.phase = PublicationPhase::Found {
            pull: pull.clone(),
            created,
        };
    }
    record.pending = None;
    record.progress.run = settle(&record.progress.run, Step::Published(pull));
    checkpoint(journal, record)
}

pub(super) fn forge_failure(error: yw_run::ForgeError) -> Failure {
    Failure::refused("forge_publication", sentence(&error.to_string()))
}

pub(super) fn handoffs_complete(record: &Record) -> bool {
    record.publication.as_ref().is_some_and(|attempt| {
        matches!(&attempt.phase, PublicationPhase::Found { .. })
            && attempt
                .target
                .items
                .iter()
                .all(|item| record.acknowledged.contains(item))
    })
}

pub(super) fn label_pending(record: &Record) -> bool {
    !record.labeled
        && label(record).is_some()
        && record.publication.as_ref().is_some_and(|attempt| {
            matches!(
                &attempt.phase,
                PublicationPhase::Found { created: true, .. }
            )
        })
}

fn label(record: &Record) -> Option<&str> {
    record.policy.as_ref()?.settings.labels.pr.as_deref()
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
    let PublicationPhase::Found { pull, .. } = attempt.phase else {
        return Ok(());
    };
    if handoffs_complete(record) && !label_pending(record) {
        return Ok(());
    }
    if let Err(error) = forge.checked_state(&attempt.target, &pull) {
        return pending_forge(journal, record, error);
    }
    let mut failure = false;
    for link in record
        .primary
        .clone()
        .into_iter()
        .chain(record.related.clone())
    {
        if record.acknowledged.contains(&link.item) {
            continue;
        }
        match review_claim(connection, &link, &pull, &attempt.target.branch).await {
            Ok(()) => {
                record.acknowledged.insert(link.item);
                checkpoint(journal, record)?;
            }
            Err(error) => {
                failure = true;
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
                checkpoint(journal, record)?;
            }
            Err(error) => {
                failure = true;
                pending_forge(journal, record, error)?;
            }
        }
    }
    if !failure && record.pending.take().is_some() {
        checkpoint(journal, record)?;
    }
    Ok(())
}

async fn review_claim(
    connection: &Connection,
    link: &LinkedClaim,
    pull: &PrRef,
    branch: &BranchName,
) -> Result<(), Failure> {
    let request = RunReviewRequest {
        identity: review_identity(link, pull),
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

fn review_identity(link: &LinkedClaim, pull: &PrRef) -> RunReviewIdentity {
    RunReviewIdentity {
        pr: pull.clone(),
        claimed_at: link.claimed_at,
    }
}

pub(super) async fn settle_claims(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    pull: &PrRef,
    state: CheckedPrStatus,
) -> Result<(), Failure> {
    let Some(attempt) = &record.publication else {
        return Ok(());
    };
    let end = match state {
        CheckedPrStatus::Merged(merged_at) => RunReviewEnd::Merged {
            base: attempt.target.base.clone(),
            merged_at,
            evidence: format!(
                "Pull request {pull} merged. Run {} checked commit {}. {} required checks passed and independent review approved it.",
                attempt.target.run.as_str(),
                attempt.target.head,
                attempt.target.checks,
            ),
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
                pending(journal, record, connection.failed(error).message)?;
            }
        }
    }
    if unfinished {
        return Ok(());
    }
    if !label_pending(record) {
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
