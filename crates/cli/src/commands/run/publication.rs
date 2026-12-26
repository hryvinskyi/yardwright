use yw_client::api::{RunReviewEnd, RunReviewIdentity, RunReviewRequest, RunSettlementRequest};
use yw_domain::ids::ItemId;
use yw_domain::review::PrRef;
use yw_run::{
    Account, PrState, PublicationAttempt, PublicationPhase, PublicationTarget, Step, Workplace,
};
use yw_run_local::before_publication;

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

fn managed_owner(record: &Record, item: ItemId) -> Option<&str> {
    (item == record.item() && pooled(record)).then(|| record.progress.run.key().as_str())
}

fn belongs_to(
    claim: &Claim,
    link: &LinkedClaim,
    connection: &Connection,
    run: Option<&str>,
) -> bool {
    claim.item == link.item
        && claim.holder == connection.me.member.handle
        && claim.claimed_at == link.claimed_at
        && claim.run.as_deref() == run
}

pub(super) async fn verify_claims(connection: &Connection, record: &Record) -> Result<(), Failure> {
    verify_recorded_claims(connection, record, false).await
}

pub(super) async fn verify_waiting_claims(
    connection: &Connection,
    record: &Record,
) -> Result<(), Failure> {
    // No claim is renewed while an agent waits for a person. The answer renews the run's own one;
    // a related one that went stale has to be claimed again before the pull request can be made.
    verify_recorded_claims(connection, record, true).await
}

async fn verify_recorded_claims(
    connection: &Connection,
    record: &Record,
    allow_stale: bool,
) -> Result<(), Failure> {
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
        let run = managed_owner(record, link.item);
        if !status
            .live
            .iter()
            .chain(status.stale.iter().filter(|held| {
                allow_stale && record.primary.as_ref() == Some(link) && held.item.id == link.item
            }))
            .any(|held| belongs_to(&held.claim, link, connection, run))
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

pub(super) async fn intent(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    rounds: &Rounds<'_>,
    forge: &GhForge,
    issues: &[u64],
) -> Result<(), Failure> {
    let clock = PublicationClock::start(record);
    if let Err(failure) = clock.account(verify_claims(connection, record).await, record) {
        return pending(journal, record, failure.message);
    }
    let run = &record.progress.run.clone();
    let (Some(place), Some(head), Some(checks)) =
        (run.workplace(), run.checked_head(), run.checks())
    else {
        return Err(Failure::refused(
            "run_evidence_missing",
            "The checked commit and required evidence are unavailable.",
        ));
    };
    let (repository, base) = clock
        .account(forge.target(), record)
        .map_err(forge_failure)?;
    if let Some(limit) = record.progress.run.limit_before_work() {
        record.progress.run = settle(&record.progress.run, limit_reached(limit));
        return checkpoint(journal, record);
    }
    let base = BranchName::parse(base)
        .map_err(|error| Failure::config("forge_target", sentence(&error.to_string())))?;
    let target = PublicationTarget {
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
        account: rounds.settings.describe.then(|| {
            Account::new(
                yw_run::work_title(&record.progress.title, &record.title),
                &record.progress.summary,
                &record.progress.assumptions,
                checks
                    .all()
                    .iter()
                    .map(|check| check.name.clone())
                    .collect(),
                &[
                    &place.tree.to_string_lossy(),
                    &record.checkout.to_string_lossy(),
                    &std::env::home_dir().unwrap_or_default().to_string_lossy(),
                ],
            )
        }),
    };
    let replaces = replaced(record);
    let prepared = clock.account(
        rounds.publisher.prepare_checked(
            place,
            &rounds.settings.base,
            &target,
            rounds.settings.referred(issues),
        ),
        record,
    );
    match prepared {
        Ok(Some(onto)) => {
            record.progress.run = settle(&record.progress.run, Step::Rebased(onto));
        }
        Ok(None) if replaces.as_ref() == Some(&target.head) => {
            let step = broken("the work is still the commit the pull request has".to_owned());
            record.progress.run = settle(&record.progress.run, step);
        }
        Ok(None) => {
            let phase = match clock.account(
                rounds
                    .trees
                    .publication_head(&rounds.settings.base, &target),
                record,
            ) {
                Ok(None) if replaces.is_some() => {
                    record.progress.run = settle(
                        &record.progress.run,
                        broken("the pull request's branch is gone from the forge".to_owned()),
                    );
                    return checkpoint(journal, record);
                }
                Ok(None) => PublicationPhase::Push,
                Ok(Some(remote)) if replaces.as_ref() == Some(&remote) => PublicationPhase::Push,
                // No write has started. A branch that appeared since reservation may
                // have a matching PR, but it does not prove a create was attempted.
                Ok(Some(remote)) => {
                    let matched = if remote == target.head {
                        match clock.account(forge.find_checked(&target), record) {
                            Ok(pull) => pull.is_some(),
                            Err(error) => return pending_forge(journal, record, error),
                        }
                    } else {
                        false
                    };
                    if !matched {
                        record.progress.run = settle(
                            &record.progress.run,
                            broken("the destination branch was taken during the run".to_owned()),
                        );
                        return checkpoint(journal, record);
                    }
                    PublicationPhase::Create
                }
                Err(yw_run_local::TreeError::RemoteStopped) => {
                    record.progress.run = settle(&record.progress.run, Step::Stopped);
                    return checkpoint(journal, record);
                }
                Err(yw_run_local::TreeError::RemoteOutOfTime) => {
                    record.progress.run = settle(&record.progress.run, limit_reached(Limit::Time));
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
            record.publication = Some(PublicationAttempt { target, phase });
        }
        Err(yw_run_local::PublishError::Tree(yw_run_local::TreeError::RemoteStopped)) => {
            record.progress.run = settle(&record.progress.run, Step::Stopped);
        }
        Err(yw_run_local::PublishError::Tree(yw_run_local::TreeError::RemoteOutOfTime)) => {
            record.progress.run = settle(&record.progress.run, limit_reached(Limit::Time));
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
            record.progress.run = settle(&record.progress.run, step);
        }
    }
    checkpoint(journal, record)
}

/// The commit the run's open pull request shows, which new work replaces: what the run pushed there
/// last, or what the forge made of it and the base.
pub(super) fn replaced(record: &Record) -> Option<CommitSha> {
    let standing = record.standing.as_ref()?;
    let shown = record.shown.as_ref().unwrap_or(&standing.target.head);
    Some(shown.clone())
}

/// The open pull request that new work updates.
fn updated(record: &Record) -> Option<(PublicationTarget, PrRef)> {
    match &record.standing {
        Some(PublicationAttempt {
            target,
            phase: PublicationPhase::Found { pull, .. },
        }) => {
            let head = replaced(record).unwrap_or_else(|| target.head.clone());
            let target = PublicationTarget {
                head,
                ..target.clone()
            };
            Some((target, pull.clone()))
        }
        _ => None,
    }
}

pub(super) struct Advance<'a> {
    pub(super) trees: &'a Trees,
    pub(super) forge: &'a GhForge,
    pub(super) publisher: &'a Publisher<'a>,
    pub(super) settings: &'a RunSettings,
    pub(super) checker: &'a Checker<'a>,
    pub(super) stop: &'a AtomicBool,
}

pub(super) async fn advance(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    work: &Advance<'_>,
) -> Result<(), Failure> {
    // A resumed attempt uses the same allowance. Count lookup and dispatch time,
    // including a pending result, without charging the evidence commands twice.
    let clock = PublicationClock::start(record);
    advance_once(connection, journal, record, work, &clock).await?;
    clock.account((), record);
    checkpoint(journal, record)
}

struct PublicationClock {
    started: Instant,
    before: time::Duration,
}

impl PublicationClock {
    fn start(record: &Record) -> Self {
        Self {
            started: Instant::now(),
            before: record.progress.run.spent().worked(),
        }
    }

    // Account for blocking operations before their outcomes can be checkpointed.
    fn account<T>(&self, outcome: T, record: &mut Record) -> T {
        let elapsed =
            time::Duration::try_from(self.started.elapsed()).unwrap_or(time::Duration::MAX);
        self.charge(&mut record.progress.run, elapsed);
        outcome
    }

    fn charge(&self, run: &mut Run, elapsed: time::Duration) {
        let charged = run.spent().worked().saturating_sub(self.before);
        if elapsed > charged {
            run.record_stage_spent(Spent::time(elapsed - charged));
        }
    }
}

async fn advance_once(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    work: &Advance<'_>,
    clock: &PublicationClock,
) -> Result<(), Failure> {
    let Advance {
        settings,
        trees,
        forge,
        ..
    } = work;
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
    let remote = match clock.account(trees.publication_head(&settings.base, target), record) {
        Ok(remote) => remote,
        Err(_) => {
            return pending(
                journal,
                record,
                "the push destination could not be read".to_owned(),
            );
        }
    };
    let replaces = replaced(record);
    // Until the push lands, the pull request it updates still shows the replaced commit.
    let unpushed_update = replaces.is_some() && remote == replaces;
    if remote.as_ref() != Some(&target.head)
        && !unpushed_update
        && let Some((_, pull)) = updated(record)
    {
        return taken_over(journal, record, forge, target, pull, clock);
    }
    if remote.as_ref().is_some_and(|head| *head != target.head) && !unpushed_update {
        return pending(
            journal,
            record,
            "the destination branch has a different commit".to_owned(),
        );
    }
    if unpushed_update && !takes_update(journal, record, forge, clock)? {
        return Ok(());
    }
    let known = if unpushed_update {
        Ok(None)
    } else {
        clock.account(forge.find_checked(target), record)
    };
    match known {
        Ok(Some(pull)) => {
            if remote.is_none()
                && !matches!(
                    clock.account(forge.checked_state(target, &pull), record),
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
    if let Some(limit) = record.progress.run.limit_before_work() {
        return stop_publication(journal, record, limit_reached(limit), Spent::default());
    }
    if let Err(failure) = clock.account(verify_claims(connection, record).await, record) {
        return pending(journal, record, failure.message);
    }
    let needs_push = remote.is_none() || unpushed_update;
    if needs_push && attempt.phase == PublicationPhase::RetryCreate {
        return pending(
            journal,
            record,
            "the pushed branch disappeared before creation could be retried".to_owned(),
        );
    }
    // A matching remote head can have arrived independently of this run.
    // Only an already identified PR takes the reconciliation path above.
    if !verify_before_push(journal, record, work, needs_push, clock)? {
        return Ok(());
    }
    if let Err(failure) = clock.account(verify_claims(connection, record).await, record) {
        return pending(journal, record, failure.message);
    }
    if let Some(limit) = record.progress.run.limit_before_work() {
        return stop_publication(journal, record, limit_reached(limit), Spent::default());
    }
    let (stage, started) = begin_stage(journal, record, Stage::Publishing)?;
    dispatch(journal, record, work, &place, target, needs_push, clock)?;
    let result = match StageResult::ended(&record.progress.run) {
        Some(ended) => ended,
        None if *record.progress.run.state() == State::Rechecking => StageResult::RecheckRequired,
        None if record.pending.is_some() => StageResult::Pending,
        None => StageResult::Passed,
    };
    record.stage(StageEvent::Finished(
        stage.finished(started.elapsed(), result),
    ));
    checkpoint(journal, record)
}

/// Whether the pull request that new work updates still shows what the run published there. The
/// work ends when it does not: a finished pull request takes no fix, and somebody else's commit is
/// never replaced.
fn takes_update(
    journal: &Journal,
    record: &mut Record,
    forge: &GhForge,
    clock: &PublicationClock,
) -> Result<bool, Failure> {
    let Some((before, pull)) = updated(record) else {
        return Ok(true);
    };
    let why = match clock.account(forge.observe(&before, &pull), record) {
        Ok(now) if now.status != CheckedPrStatus::Open => {
            "the pull request was merged or closed before the fix reached it"
        }
        Ok(now) if now.head != before.head => OTHERS_COMMIT,
        Ok(_) => return Ok(true),
        Err(yw_run::ForgeError::Retargeted(_)) => OTHER_BRANCHES,
        Err(error) => {
            pending_forge(journal, record, error)?;
            return Ok(false);
        }
    };
    stop_publication(journal, record, broken(why.to_owned()), Spent::default())?;
    Ok(false)
}

const OTHERS_COMMIT: &str = "somebody else changed the pull request's branch";
const OTHER_BRANCHES: &str = "the pull request no longer joins the branches it was opened with";

/// The branch of the updated pull request is at neither the replaced commit nor the new one. The
/// push can still have landed before that; without it the work ends and the pull request is left
/// as it is.
fn taken_over(
    journal: &Journal,
    record: &mut Record,
    forge: &GhForge,
    target: &PublicationTarget,
    pull: PrRef,
    clock: &PublicationClock,
) -> Result<(), Failure> {
    let held = forge
        .observe(target, &pull)
        .and_then(|now| forge.holds(target, &now));
    let why = match clock.account(held, record) {
        Ok(true) => return found(journal, record, pull, false),
        Ok(false) => OTHERS_COMMIT,
        Err(yw_run::ForgeError::Retargeted(_)) => OTHER_BRANCHES,
        Err(error) => return pending_forge(journal, record, error),
    };
    stop_publication(journal, record, broken(why.to_owned()), Spent::default())
}

fn verify_before_push(
    journal: &Journal,
    record: &mut Record,
    work: &Advance<'_>,
    needs_push: bool,
    clock: &PublicationClock,
) -> Result<bool, Failure> {
    let (stage, started) = begin_stage(journal, record, Stage::BeforePush)?;
    let result = before_publication(
        work.checker,
        work.trees,
        work.settings,
        &journal.records(),
        &record.progress.run,
        work.stop,
    );
    let outcome = match &result {
        Ok(_) => StageResult::Passed,
        Err((step, _)) => StageResult::step(step),
    };
    record.stage(StageEvent::Finished(
        stage.finished(started.elapsed(), outcome),
    ));
    let spent = match &result {
        Ok(spent) | Err((_, spent)) => *spent,
    };
    record.progress.run.record_stage_spent(spent);
    clock.account((), record);
    match result {
        Ok(_) => {
            if let Some(limit) = record.progress.run.limit_before_work() {
                stop_publication(journal, record, limit_reached(limit), Spent::default())?;
                return Ok(false);
            }
            checkpoint(journal, record)?;
            Ok(true)
        }
        Err((step, _)) => {
            not_accepted(record, step, needs_push);
            checkpoint(journal, record)?;
            Ok(false)
        }
    }
}

/// Settles a run whose commands before the push did not accept its work. Held up once the forge has
/// the commit, the run keeps its attempt: nothing else says that the branch there is its own.
fn not_accepted(record: &mut Record, step: Step, needs_push: bool) {
    record.progress.run = settle(&record.progress.run, step);
    record.pending = None;
    if needs_push || record.progress.run.held_up().is_none() {
        record.publication = None;
    }
}

fn dispatch(
    journal: &Journal,
    record: &mut Record,
    work: &Advance<'_>,
    place: &Workplace,
    target: &PublicationTarget,
    needs_push: bool,
    clock: &PublicationClock,
) -> Result<(), Failure> {
    let Advance {
        publisher,
        settings,
        trees,
        forge,
        ..
    } = work;
    if needs_push {
        if let Some(limit) = record.progress.run.limit_before_work() {
            return stop_publication(journal, record, limit_reached(limit), Spent::default());
        }
        if !takes_update(journal, record, forge, clock)? {
            return Ok(());
        }
        match clock.account(
            publisher.push_checked(
                place,
                &settings.base,
                target,
                replaced(record).as_ref(),
                settings.referred(&target.issues),
            ),
            record,
        ) {
            Ok(Some(base)) => {
                record.progress.run = settle(&record.progress.run, Step::Rebased(base));
                record.publication = None;
                record.pending = None;
                journal.note("the remote base moved before the first push, so checks and review are required again");
                return checkpoint(journal, record);
            }
            Ok(None) => {}
            Err(yw_run_local::PublishError::Policy(why)) => {
                return stop_publication(
                    journal,
                    record,
                    Step::Failed(RunFailure::WorkChanged(why)),
                    Spent::default(),
                );
            }
            Err(error) => {
                tracing::debug!(error = %error, "the publication push could not be confirmed");
                return pending(
                    journal,
                    record,
                    "the push could not be confirmed; check the remote branch and resume"
                        .to_owned(),
                );
            }
        }
    }
    if let Err(error) = clock.account(publisher.require_current(place, &target.head), record) {
        tracing::debug!(error = %error, "the current run policy or tree differs from the publication");
        return pending(
            journal,
            record,
            "the local policy or tree changed after publication started".to_owned(),
        );
    }
    // The base of an open pull request moves on without it. A run that brings the base in opens one on
    // an older base too: the forge then checks the two together.
    let may_be_behind =
        updated(record).is_some() || settings.ci.as_ref().is_some_and(|ci| ci.bring_in_base);
    // Confirm both refs in the same advertisement after push or evidence collection.
    match clock.account(trees.publication_heads(&settings.base, target), record) {
        Ok((Some(base), Some(head)))
            if head == target.head && (base == place.base || may_be_behind) => {}
        Ok((Some(base), _)) if base != place.base && !may_be_behind => {
            return stop_publication(
                journal,
                record,
                Step::Failed(RunFailure::WorkChanged(
                    "the remote base changed after the push; start a new run for fresh checks and review"
                        .to_owned(),
                )),
                Spent::default(),
            );
        }
        Ok((Some(_), _)) => {
            return pending(
                journal,
                record,
                "the pushed commit could not be confirmed".to_owned(),
            );
        }
        _ => {
            return pending(
                journal,
                record,
                "the current remote base could not be confirmed".to_owned(),
            );
        }
    }
    if let Some((_, pull)) = updated(record) {
        return found(journal, record, pull, false);
    }
    if let Some(limit) = record.progress.run.limit_before_work() {
        return stop_publication(journal, record, limit_reached(limit), Spent::default());
    }
    if let Some(attempt) = &mut record.publication {
        attempt.phase = PublicationPhase::Create;
    }
    checkpoint(journal, record)?;
    match clock.account(
        forge.open_checked(target, settings.pull_request.draft),
        record,
    ) {
        Ok(pull) => found(journal, record, pull, true),
        Err(
            error @ (yw_run::ForgeError::CreateRefused { .. }
            | yw_run::ForgeError::NotDispatched(_)),
        ) => {
            if let Some(attempt) = &mut record.publication {
                attempt.phase = PublicationPhase::RetryCreate;
            }
            pending_forge(journal, record, error)
        }
        Err(error) => match clock.account(forge.find_checked(target), record) {
            Ok(Some(pull)) => found(journal, record, pull, false),
            Err(reconcile @ yw_run::ForgeError::RetryAfter { .. }) => {
                pending_forge(journal, record, reconcile)
            }
            _ => pending(journal, record, format!("creation is uncertain: {error}")),
        },
    }
}

fn stop_publication(
    journal: &Journal,
    record: &mut Record,
    step: Step,
    spent: Spent,
) -> Result<(), Failure> {
    record.progress.run = stepped(&record.progress.run, step, spent);
    record.publication = None;
    record.pending = None;
    checkpoint(journal, record)
}

fn found(
    journal: &Journal,
    record: &mut Record,
    pull: PrRef,
    created: bool,
) -> Result<(), Failure> {
    let before = record.standing.take();
    (record.shown, record.kept) = (None, None);
    let created = created
        || before.as_ref().is_some_and(|standing| {
            matches!(
                standing.phase,
                PublicationPhase::Found { created: true, .. }
            )
        });
    if let Some(attempt) = &mut record.publication {
        attempt.phase = PublicationPhase::Found {
            pull: pull.clone(),
            created,
        };
    }
    if let Some(before) = before {
        record.text_of.push(before.target);
    }
    record.pending = None;
    record.progress.run = settle(&record.progress.run, Step::Published(pull));
    checkpoint(journal, record)
}

pub(super) fn forge_failure(error: yw_run::ForgeError) -> Failure {
    Failure::refused("forge_publication", sentence(&error.to_string()))
        .telling("The forge did not do what the run asked of it.")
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
    let PublicationPhase::Found { pull, .. } = attempt.phase else {
        return Ok(());
    };
    renew_text(journal, record, forge, &attempt.target, &pull)?;
    if handoffs_complete(record) && !label_pending(record) {
        if clear_handoff_pending(record) {
            checkpoint(journal, record)?;
        }
        return Ok(());
    }
    if let Err(error) = forge.checked_state(&attempt.target, &pull) {
        return pending_forge(journal, record, error);
    }
    for link in record
        .primary
        .clone()
        .into_iter()
        .chain(record.related.clone())
    {
        if record.acknowledged.contains(&link.item) {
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
    target: &PublicationTarget,
    pull: &PrRef,
) -> Result<(), Failure> {
    if record.text_of.is_empty() {
        return Ok(());
    }
    if let Err(error) = forge.renew_text(pull, &record.text_of, target) {
        tracing::debug!(%error, "the pull request keeps the text of an earlier commit");
        journal.note("pull_request_text_unchanged");
        return Ok(());
    }
    record.text_of.clear();
    checkpoint(journal, record)
}

async fn review_claim(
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
            evidence: format!(
                "Pull request {pull} merged. Run {} checked commit {}. {} required checks passed and independent review approved it.{}",
                attempt.target.run.as_str(),
                attempt.target.head,
                attempt.target.checks,
                if observed.head == attempt.target.head {
                    String::new()
                } else {
                    format!(
                        " Commits added after it, up to {}, were not checked by the run.",
                        observed.head
                    )
                },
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
mod accounting {
    use super::*;
    use time::Duration;
    use yw_run::Limits;

    #[test]
    fn completed_evidence_counts_once_across_publication_checkpoints() {
        let mut run = Run::new(
            RunKey::parse("r-1").unwrap(),
            ItemId(42),
            Limits::new(Duration::MINUTE, 1, None).unwrap(),
        );
        run.record_stage_spent(Spent::time(Duration::seconds(11)));
        let clock = PublicationClock {
            started: Instant::now(),
            before: run.spent().worked(),
        };
        clock.charge(&mut run, Duration::seconds(2));
        run.record_stage_spent(Spent::time(Duration::seconds(5)));
        clock.charge(&mut run, Duration::seconds(8));
        assert_eq!(run.spent().worked(), Duration::seconds(19));
        clock.charge(&mut run, Duration::seconds(8));
        assert_eq!(run.spent().worked(), Duration::seconds(19));
    }
}

#[cfg(test)]
mod before_push {
    use super::*;

    #[test]
    fn only_a_run_held_up_after_its_push_goes_on_with_the_same_publication() {
        let sha = CommitSha::parse("0000000000000000000000000000000000000001").unwrap();
        let mut record = super::super::initial_journal::initial()
            .persist(|_| Ok(()))
            .unwrap();
        record.publication = Some(PublicationAttempt {
            target: PublicationTarget {
                run: record.progress.run.key().clone(),
                repository: "acme/api".to_owned(),
                base: BranchName::parse("release").unwrap(),
                branch: BranchName::parse("alice/work").unwrap(),
                head: sha,
                items: vec![ItemId(1)],
                issues: Vec::new(),
                checks: 1,
                account: None,
            },
            phase: PublicationPhase::RetryCreate,
        });
        let held_up = || Step::HeldUp("no memory".to_owned());
        for (step, needs_push, kept) in [
            (held_up(), false, true),
            (held_up(), true, false),
            (Step::Stopped, false, false),
        ] {
            let mut record = record.clone();
            let told = format!("{step:?}, needs_push {needs_push}");
            not_accepted(&mut record, step, needs_push);
            assert_eq!(record.publication.is_some(), kept, "{told}");
        }
    }
}
