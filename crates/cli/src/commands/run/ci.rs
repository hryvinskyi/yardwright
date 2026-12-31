//! The forge's checks on a run's open pull request: waited for, returned to the agent when they
//! refuse the commit, and answered with the repository's comment when they accept it.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::sessions::{PutOff, WhyPutOff};
use yw_domain::run::words::SaidToRun;
use yw_run::{
    Check, Checks, CiCheck, CiStanding, Expect, GoingBack, PublicationTarget, State, Step,
    judge_ci, mended_on_the_base, refused_for_a_person,
};
use yw_run_local::{
    CheckedPrStatus, CiJob, CiSettings, GhForge, Progress, Stage, StageEvent, StageResult, Trees,
    Words, going_back, way_back,
};

use super::super::journal::Journal;
use super::super::journal::record::{CiOutcome, CiRecord, Record};
use super::super::way_back::request_in;
use super::publication::by_its_base_now;
use super::reviewed::reconcile_review;
use super::saved::{begin_stage, checkpoint};
use super::start::may_take_its_base;
use super::stepping::settle;
use crate::context::Connection;
use crate::failure::Failure;

/// What reads the forge's checks and the published branch.
pub(super) struct Watch<'a> {
    pub(super) forge: &'a GhForge,
    pub(super) trees: &'a Trees,
    pub(super) base: &'a str,
    pub(super) settings: &'a CiSettings,
    pub(super) stop: &'a AtomicBool,
    /// Whether the run still has the tree a fix is made in. Without it a refusal is a person's, and
    /// what a person says waits.
    pub(super) fixable: bool,
    /// What the person who runs it says meanwhile.
    pub(super) words: &'a dyn Words,
}

/// Whether the run's pull request still has the forge's checks, or the comment that follows them,
/// ahead of it.
pub(super) fn due(record: &Record) -> bool {
    let Some(settings) = settings_of(record) else {
        return false;
    };
    let Some((target, _)) = published(record) else {
        return false;
    };
    matches!(
        record.progress.run.state(),
        State::WaitingForCi(_) | State::WaitingForPerson(_)
    ) && record.ci.as_ref().is_none_or(|ci| {
        ci.head != target.head
            || ci.outcome != Some(CiOutcome::Accepted)
            || (settings.comment.is_some() && !ci.commented)
    })
}

pub(super) fn settings_of(record: &Record) -> Option<&CiSettings> {
    record.policy.as_ref()?.settings.ci.as_ref()
}

/// The publication whose checks are the run's to follow: its own. Those of a commit that it did not make
/// are for whoever made that one.
pub(super) fn published(record: &Record) -> Option<(PublicationTarget, PrRef)> {
    let attempt = record.publication.as_ref()?;
    Some((attempt.target.clone(), attempt.published_in()?.clone()))
}

/// The publication at the commit the forge's checks judge now: the published one, or what the forge
/// made of it and the base.
fn followed(record: &Record, target: &PublicationTarget) -> PublicationTarget {
    let with_base = record
        .ci
        .as_ref()
        .filter(|ci| ci.head == target.head)
        .and_then(|ci| ci.with_base.clone());
    PublicationTarget {
        head: with_base.unwrap_or_else(|| target.head.clone()),
        ..target.clone()
    }
}

/// Follows the forge's checks on the published commit until they answer, the time for them is up,
/// or the pull request is no longer the run's to follow. Work they refuse is with the agent again
/// when this returns. An earlier acceptance whose comment is still owed is not relied on: the checks
/// can have run again since.
///
/// # Errors
/// A [`Failure`] when the journal cannot be written.
pub(super) async fn follow(
    connection: &Connection,
    journal: &Journal,
    record: &mut Record,
    watch: &Watch<'_>,
) -> Result<(), Failure> {
    let Some((target, pull)) = published(record) else {
        return Ok(());
    };
    match record.ci.as_mut().filter(|ci| ci.head == target.head) {
        Some(ci) => ci.outcome = None,
        None => record.ci = Some(CiRecord::of(target.head.clone())),
    }
    if !matches!(record.progress.run.state(), State::WaitingForCi(_)) {
        record.progress.run = settle(&record.progress.run, Step::AwaitsCi);
    }
    let (stage, started) = begin_stage(journal, record, Stage::Ci)?;
    checkpoint(journal, record)?;
    let answer = answer(journal, record, watch, &target, &pull).await?;
    let ended = matches!(answer, Answer::Ended);
    let told = match &answer {
        Answer::Told(said) => Some(said.key.clone()),
        Answer::GoesBack(going) => Some(going.request.said().key.clone()),
        Answer::Judged(_)
        | Answer::Left(_)
        | Answer::Elsewhere
        | Answer::Ended
        | Answer::Stopped => None,
    };
    let (outcome, step, result) = match answer {
        Answer::Judged(checks) if checks.passed() => (
            Some(CiOutcome::Accepted),
            Step::Checked(checks),
            StageResult::Passed,
        ),
        Answer::Judged(checks) => (
            Some(CiOutcome::Refused),
            Step::Checked(checks),
            StageResult::ChangesRequested,
        ),
        Answer::Left(outcome) => (Some(outcome), Step::Unanswered, StageResult::Pending),
        Answer::Elsewhere => (None, Step::Unanswered, StageResult::Pending),
        Answer::Ended => (None, Step::Unanswered, StageResult::Passed),
        Answer::Told(said) => (None, Step::Told(said), StageResult::ChangesRequested),
        Answer::GoesBack(going) => (None, Step::GoesBack(going), StageResult::ChangesRequested),
        Answer::Stopped => (None, Step::Stopped, StageResult::Stopped),
    };
    if let Some(ci) = &mut record.ci {
        ci.outcome = outcome;
    }
    record.stage(StageEvent::Finished(
        stage.finished(started.elapsed(), result),
    ));
    record.progress.run = settle(&record.progress.run, step);
    let run = &record.progress.run;
    if matches!(run.state(), State::Implementing(_)) || run.going_back().is_some() {
        record.standing = record.publication.take();
    }
    checkpoint(journal, record)?;
    if let Some(key) = told {
        watch.words.written_down(&key);
    }
    if ended {
        return reconcile_review(connection, journal, record, &pull).await;
    }
    comment(journal, record, watch, &target, &pull)
}

enum Answer {
    /// Every check answered.
    Judged(Checks),
    /// A person has to take it from here.
    Left(CiOutcome),
    /// The pull request goes into another base than the run works against, which its person has to agree to.
    Elsewhere,
    /// The pull request was merged or closed meanwhile.
    Ended,
    /// The person who runs it said what else to do.
    Told(SaidToRun),
    /// They said where to go back to, and all that is in the tree is saved.
    GoesBack(Box<GoingBack>),
    /// A person stopped the run.
    Stopped,
}

async fn answer(
    journal: &Journal,
    record: &mut Record,
    watch: &Watch<'_>,
    target: &PublicationTarget,
    pull: &PrRef,
) -> Result<Answer, Failure> {
    let every = Duration::try_from(watch.settings.every).unwrap_or(Duration::from_secs(30));
    let timeout = Duration::try_from(watch.settings.timeout).unwrap_or_default();
    let mut started = Instant::now();
    let mut accepted_before = false;
    let mut unread = false;
    let mut base_comes = false;
    // Once for each wait: work that the checks refuse with the base in is refused with the next one too.
    let mut base_is_in = false;
    let mut turned_down = false;
    loop {
        if watch.stop.load(Ordering::Relaxed) {
            return Ok(Answer::Stopped);
        }
        let target = &followed(record, target);
        let looked = look(watch, target, pull);
        if matches!(looked, Ok(Look::Jobs(_))) {
            let before = record.progress.sessions.clone();
            let said = said_since(record, watch);
            if let Some(answer) = said.and_then(|said| heard(said, record, watch, target)) {
                return Ok(answer);
            }
            if record.progress.sessions != before {
                checkpoint(journal, record)?;
            }
        }
        match looked {
            Ok(Look::Ended) => return Ok(Answer::Ended),
            Ok(Look::Moved(head)) => {
                record.apart.head = head;
                return Ok(Answer::Left(CiOutcome::OtherCommit));
            }
            Ok(Look::Elsewhere(base)) => {
                record.apart.base = Some(base);
                return Ok(Answer::Elsewhere);
            }
            Ok(Look::Catching) => accepted_before = false,
            Ok(Look::WithBase(head)) => {
                if !base_is_in {
                    started = Instant::now();
                }
                (accepted_before, base_comes, base_is_in) = (false, false, true);
                if let Some(ci) = &mut record.ci {
                    ci.go_on_with(head);
                }
                journal.note("ci_base_brought_in");
                checkpoint(journal, record)?;
                continue;
            }
            Ok(Look::Jobs(mut jobs)) => {
                unread = false;
                let ci = record
                    .ci
                    .get_or_insert_with(|| CiRecord::of(target.head.clone()));
                for job in &mut jobs {
                    // The forge can still list the refused run for a moment after it was started again.
                    if job.job.is_some_and(|id| ci.restarted.contains(&id)) {
                        job.check.standing = CiStanding::Running;
                    }
                }
                let checks = checks_of(&jobs);
                let standing = judge_ci(&checks, &watch.settings.required);
                match standing {
                    // The old commit keeps its refusal until the branch shows the new one.
                    _ if base_comes => {}
                    CiStanding::Running | CiStanding::Skipped => {}
                    // A workflow that starts after another has ended appears a moment later.
                    CiStanding::Passed if !accepted_before => {}
                    CiStanding::Passed => return Ok(judged(watch, target, &jobs, watch.fixable)),
                    CiStanding::Interrupted => {
                        return Ok(Answer::Left(CiOutcome::Interrupted));
                    }
                    CiStanding::Cancelled => {
                        if ci.reruns >= watch.settings.reruns
                            || !started_again(watch, target, &jobs, ci)
                        {
                            return Ok(Answer::Left(CiOutcome::Interrupted));
                        }
                        journal.note("ci_cancelled_jobs_started_again");
                        checkpoint(journal, record)?;
                    }
                    CiStanding::Refused => {
                        if ci.reruns < watch.settings.reruns
                            && started_again(watch, target, &jobs, ci)
                        {
                            journal.note("ci_refused_jobs_started_again");
                            checkpoint(journal, record)?;
                        } else if !base_is_in && mended(watch, target, &checks) {
                            if let Err(refused) = may_take_its_base(record, journal) {
                                journal.note("ci_base_not_brought_in");
                                journal.note(&refused.message);
                                return Ok(Answer::Left(CiOutcome::Refused));
                            }
                            if let Some(ci) = &mut record.ci {
                                ci.base_asked = true;
                            }
                            checkpoint(journal, record)?;
                            match watch.forge.bring_in_base(target, pull) {
                                Ok(true) => base_comes = true,
                                Ok(false) if turned_down => {
                                    journal.note("ci_base_not_brought_in");
                                    return Ok(Answer::Left(CiOutcome::Refused));
                                }
                                // The branch can be at the merge of an earlier request already.
                                Ok(false) => turned_down = true,
                                // The next look shows whether the forge took the request.
                                Err(error) => {
                                    tracing::debug!(%error, "the base may not have been asked for");
                                }
                            }
                        } else {
                            let fixable = watch.fixable && ci.with_base.is_none();
                            return Ok(judged(watch, target, &jobs, fixable));
                        }
                    }
                }
                accepted_before = standing == CiStanding::Passed;
            }
            Err(error) => {
                tracing::debug!(%error, "the forge's checks could not be read");
                accepted_before = false;
                if !std::mem::replace(&mut unread, true) {
                    journal.note("ci_unread");
                }
            }
        }
        if started.elapsed() >= timeout {
            return Ok(Answer::Left(CiOutcome::TimedOut));
        }
        pause(every, watch.stop).await;
    }
}

/// What the person said since, once the pull request is known to show the commit of the tree a fix is
/// made in: with the base in, or asked for, its branch is or can be ahead of that tree. Which words the
/// machine cannot do is noted in `record`.
fn said_since(record: &mut Record, watch: &Watch<'_>) -> Option<SaidToRun> {
    let ci = record.ci.as_ref();
    if !watch.fixable || ci.is_some_and(|ci| ci.base_asked || ci.with_base.is_some()) {
        return None;
    }
    let said = record.progress.next_words(watch.words);
    // Stopped while it asked, the run leaves them where they wait.
    said.filter(|_| !watch.stop.load(Ordering::Relaxed))
}

/// What the run does now about what was `said`. `None` when it cannot go back as that asks: the words wait
/// on, and why is noted in `record`.
fn heard(
    said: SaidToRun,
    record: &mut Record,
    watch: &Watch<'_>,
    target: &PublicationTarget,
) -> Option<Answer> {
    let Some(request) = request_in(&said) else {
        return Some(Answer::Told(said));
    };
    let Progress { run, sessions, .. } = &record.progress;
    let place = run.workplace()?;
    let settings = record.policy.as_ref().map(|policy| &policy.settings);
    let issues = settings.map_or(&[][..], |settings| settings.referred(&target.issues));
    let going = way_back(watch.trees, run, sessions.as_ref(), &request)
        .and_then(|to| Ok(going_back(watch.trees, place, request, to, issues)?));
    match going {
        Ok(going) => Some(Answer::GoesBack(Box::new(going))),
        Err(error) => {
            let why = error.why().unwrap_or(WhyPutOff::Other);
            let put_off = PutOff { key: said.key, why };
            record.progress.puts_off(Some(put_off));
            None
        }
    }
}

enum Look {
    Jobs(Vec<CiJob>),
    /// The pull request does not show the pushed commit yet.
    Catching,
    /// The base is in: the branch is at the forge's own merge of the two, this commit.
    WithBase(CommitSha),
    /// Somebody else pushed to the branch: this commit, when it is on top of the pushed one.
    Moved(Option<CommitSha>),
    /// Somebody else gave the pull request this base.
    Elsewhere(BranchName),
    Ended,
}

fn look(
    watch: &Watch<'_>,
    target: &PublicationTarget,
    pull: &PrRef,
) -> Result<Look, yw_run::ForgeError> {
    let look = |target: &PublicationTarget| watch.forge.observe(target, pull);
    let (observed, goes) = by_its_base_now(target, look)?;
    if observed.status != CheckedPrStatus::Open {
        return Ok(Look::Ended);
    }
    if goes.base != target.base {
        return Ok(Look::Elsewhere(goes.base));
    }
    if observed.head != target.head {
        if watch.settings.bring_in_base
            && let Some(base) = watch.forge.base_merged_by(target, &observed.head)?
        {
            match watch
                .trees
                .is_plain_merge(watch.base, target, &observed.head, &base)
            {
                Ok(true) => return Ok(Look::WithBase(observed.head)),
                Ok(false) => {}
                Err(error) => {
                    tracing::debug!(%error, "what the merge holds could not be read");
                    return Ok(Look::Catching);
                }
            }
        }
        let pushed = watch.trees.publication_head(watch.base, target);
        return Ok(match pushed {
            Ok(Some(head)) if head != target.head => {
                let is_on_it = watch.forge.holds_below(target, &head)?;
                Look::Moved(is_on_it.then_some(head))
            }
            _ => Look::Catching,
        });
    }
    watch.forge.ci(target).map(Look::Jobs)
}

fn checks_of(jobs: &[CiJob]) -> Vec<CiCheck> {
    jobs.iter().map(|job| job.check.clone()).collect()
}

/// Whether bringing the base in settles the refusal: a person would have to, and the base's newest
/// commit, which this one lacks, shows it mended.
fn mended(watch: &Watch<'_>, target: &PublicationTarget, checks: &[CiCheck]) -> bool {
    if !watch.settings.bring_in_base || !refused_for_a_person(checks, &watch.settings.person) {
        return false;
    }
    let on_the_base = || -> Result<bool, yw_run::ForgeError> {
        let Some(head) = watch.forge.newer_base(target)? else {
            return Ok(false);
        };
        let base = watch.forge.ci(&PublicationTarget {
            head,
            ..target.clone()
        })?;
        Ok(mended_on_the_base(checks, &checks_of(&base)))
    };
    on_the_base().unwrap_or_else(|error| {
        tracing::debug!(%error, "the base's checks could not be read");
        false
    })
}

/// Starts the refused jobs again by `rerun`, which says whether the forge took a workflow, and then
/// those that were cut off. Whether every refused one could be; where none refused, whether every one
/// that was cut off could.
fn restart(jobs: &[CiJob], ci: &mut CiRecord, rerun: impl Fn(u64) -> bool) -> bool {
    let of = |standing: CiStanding| {
        jobs.iter()
            .filter(move |job| job.check.standing == standing)
    };
    let Some(refused) = of(CiStanding::Refused)
        .map(|job| job.workflow)
        .collect::<Option<BTreeSet<_>>>()
    else {
        return false;
    };
    let cut_off: BTreeSet<_> = of(CiStanding::Cancelled)
        .filter_map(|job| job.workflow)
        .filter(|workflow| !refused.contains(workflow))
        .collect();
    if refused.is_empty() && cut_off.is_empty() {
        return false;
    }
    ci.reruns += 1;
    let mut again = |workflow: &u64| {
        let taken = rerun(*workflow);
        if taken {
            ci.restarted.extend(
                of(CiStanding::Refused)
                    .chain(of(CiStanding::Cancelled))
                    .filter(|job| job.workflow == Some(*workflow))
                    .filter_map(|job| job.job),
            );
        }
        taken
    };
    if !refused.iter().all(&mut again) {
        return false;
    }
    let every_other = cut_off.iter().all(again);
    every_other || !refused.is_empty()
}

fn started_again(
    watch: &Watch<'_>,
    target: &PublicationTarget,
    jobs: &[CiJob],
    ci: &mut CiRecord,
) -> bool {
    restart(jobs, ci, |workflow| {
        watch
            .forge
            .rerun_failed(target, workflow)
            .inspect_err(|error| tracing::debug!(%error, "the jobs could not be started again"))
            .is_ok()
    })
}

/// What the checks say once all have answered. A refusal is an agent's to answer where the commit
/// is `fixable`: the run has the tree that made it.
fn judged(watch: &Watch<'_>, target: &PublicationTarget, jobs: &[CiJob], fixable: bool) -> Answer {
    let refused = |job: &CiJob| job.check.standing == CiStanding::Refused;
    if !fixable && jobs.iter().any(refused)
        || refused_for_a_person(&checks_of(jobs), &watch.settings.person)
    {
        return Answer::Left(CiOutcome::Refused);
    }
    let for_a_person =
        |job: &CiJob| refused(job) && watch.settings.person.contains(&job.check.name);
    let checks = jobs
        .iter()
        .filter(|job| job.check.standing == CiStanding::Passed || refused(job))
        .filter(|job| !for_a_person(job))
        .map(|job| {
            let passed = job.check.standing == CiStanding::Passed;
            Check {
                expect: Expect::Pass,
                name: format!("{} (on the pull request)", job.check.name),
                passed,
                output: if passed {
                    String::new()
                } else {
                    job.job
                        .and_then(|id| watch.forge.ci_log(target, id))
                        .unwrap_or_else(|| "Its log could not be read.".to_owned())
                },
                whole: None,
                by: None,
            }
        })
        .collect();
    // Reading the logs takes a while, and a stop meanwhile must start no agent and say nothing.
    if watch.stop.load(Ordering::Relaxed) {
        return Answer::Stopped;
    }
    Checks::new(checks).map_or(Answer::Left(CiOutcome::Interrupted), Answer::Judged)
}

/// Says the repository's comment for the accepted commit, once.
fn comment(
    journal: &Journal,
    record: &mut Record,
    watch: &Watch<'_>,
    target: &PublicationTarget,
    pull: &PrRef,
) -> Result<(), Failure> {
    let Some(comment) = &watch.settings.comment else {
        return Ok(());
    };
    let judged = followed(record, target);
    let Some(ci) = record.ci.as_mut().filter(|ci| {
        ci.head == target.head && ci.outcome == Some(CiOutcome::Accepted) && !ci.commented
    }) else {
        return Ok(());
    };
    match watch
        .forge
        .comment_once(&judged, pull, &comment.on(&judged.head))
    {
        Ok(()) => {
            ci.commented = true;
            journal.note("ci_comment_posted");
        }
        Err(error) => {
            tracing::debug!(%error, "the comment for the accepted commit is pending");
            journal.note("ci_comment_pending");
        }
    }
    checkpoint(journal, record)
}

async fn pause(time: Duration, stop: &AtomicBool) {
    let until = Instant::now() + time;
    while Instant::now() < until && !stop.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(100).min(time)).await;
    }
}

/// What a program reads of the forge's checks on the run's pull request.
#[derive(Serialize)]
pub(super) struct Followed<'a> {
    /// The commit they judge.
    commit: &'a str,
    /// What the last wait for them came to, once one has ended.
    outcome: Option<CiOutcome>,
    /// Whether the comment for the accepted commit is on the pull request.
    commented: bool,
}

/// Where the forge's checks on the run's pull request stand, if the run follows them.
pub(super) fn state(record: &Record) -> Option<Followed<'_>> {
    let (target, _) = published(record)?;
    let ci = record.ci.as_ref().filter(|ci| ci.head == target.head)?;
    Some(Followed {
        commit: ci.with_base.as_ref().unwrap_or(&ci.head).as_str(),
        outcome: ci.outcome,
        commented: ci.commented,
    })
}

/// The checks of the forge on a pull request that waits for its person.
fn waited_for(record: &Record) -> Option<&CiRecord> {
    record.ci.as_ref().filter(|ci| {
        published(record).is_some_and(|(target, _)| target.head == ci.head)
            && matches!(record.progress.run.state(), State::WaitingForPerson(_))
    })
}

/// Whether the settings have something said on the pull request that `ci` does not know to be there.
fn owes_comment(record: &Record, ci: &CiRecord) -> bool {
    !ci.commented && settings_of(record).is_some_and(|settings| settings.comment.is_some())
}

/// What there is to do, once nobody is at the run, about how the wait for the forge's checks ended. It
/// names what it is about: other words may stand between the checks and it.
pub(super) fn advice(record: &Record) -> Option<&'static str> {
    let ci = waited_for(record)?;
    match ci.outcome? {
        CiOutcome::Accepted if owes_comment(record, ci) => Some(", resume to post the comment"),
        CiOutcome::Interrupted => Some(", resume once the check has run"),
        CiOutcome::TimedOut => Some(", resume to wait for its checks again"),
        CiOutcome::Accepted | CiOutcome::Refused | CiOutcome::OtherCommit => None,
    }
}

/// What the run's line adds about the forge's checks.
pub(super) fn describe(record: &Record) -> &'static str {
    let Some(ci) = waited_for(record) else {
        return "";
    };
    match ci.outcome {
        Some(CiOutcome::Accepted) if ci.commented => {
            ": its checks accepted the commit and the comment was posted"
        }
        Some(CiOutcome::Accepted) if owes_comment(record, ci) => {
            ": its checks accepted the commit, but the comment is not posted"
        }
        Some(CiOutcome::Accepted) => ": its checks accepted the commit",
        Some(CiOutcome::Refused) if ci.with_base.is_some() => {
            ": its checks refuse the commit with the base brought in"
        }
        Some(CiOutcome::Refused) => ": its checks refuse the commit",
        Some(CiOutcome::Interrupted) => ": a check on it was cancelled or needs a person",
        Some(CiOutcome::TimedOut) => ": its checks gave no answer in time",
        Some(CiOutcome::OtherCommit) => {
            ": somebody pushed another commit, which the run left alone"
        }
        None => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: u64, workflow: Option<u64>, standing: CiStanding) -> CiJob {
        CiJob {
            check: CiCheck {
                name: format!("job {id}"),
                standing,
            },
            job: Some(id),
            workflow,
        }
    }

    #[test]
    fn a_job_that_was_cut_off_never_keeps_a_refused_one_from_running_again() {
        use CiStanding::{Cancelled, Refused};
        let refused = || job(1, Some(31), Refused);
        let cut_off = || job(2, Some(30), Cancelled);
        for (jobs, taken, went_on, restarted) in [
            (vec![cut_off(), refused()], vec![30, 31], true, vec![1, 2]),
            (vec![cut_off(), refused()], vec![31], true, vec![1]),
            (vec![cut_off(), refused()], vec![30], false, vec![]),
            (vec![cut_off()], vec![30], true, vec![2]),
            (vec![cut_off()], vec![], false, vec![]),
            (
                vec![refused(), job(3, None, Refused)],
                vec![31],
                false,
                vec![],
            ),
            (
                vec![refused(), job(3, None, Cancelled)],
                vec![31],
                true,
                vec![1],
            ),
        ] {
            let head = CommitSha::parse("0000000000000000000000000000000000000001").unwrap();
            let mut ci = CiRecord::of(head);
            let answer = restart(&jobs, &mut ci, |workflow| taken.contains(&workflow));
            assert_eq!(
                (answer, ci.restarted.into_iter().collect::<Vec<_>>()),
                (went_on, restarted),
                "{jobs:?} where the forge takes {taken:?}"
            );
        }
    }
}
