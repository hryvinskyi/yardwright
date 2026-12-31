//! The frame of a pass that reads the outside tracker on a schedule, under the token of the
//! project's reader: the hold on the project, the reader's token, what is left of its allowance,
//! the order of the pass's steps and how a pass that stopped early says so.
//!
//! A pass holds its project for itself, so no two runs of it overlap; a hold left by a run that
//! stopped runs out and the next run takes it. It reads under the reader's token and no other.
//! With no token yw can use for the reader the pass stops before it calls the tracker, and the
//! reader and every admin are told once: no message follows while the outage lasts, and the next
//! outage, after a pass that read again, is told again. Each step runs under the token the reader
//! stores when it begins: one they deleted meanwhile stops the pass there, and one they replaced
//! gives way to the new one. The reader's allowance is shared with
//! every other pass that reads under that token: before each step the pass looks at what the
//! tracker last said was left, and stops when it is too little, saying which step the next pass
//! starts from; a step once begun reads to its end. Steps run in a fixed order, a pass starting
//! where the last one stopped and going once round.
//!
//! What a step reads it reads before it opens the transaction that stores what it found, and
//! each step stores its own findings: a pass that stops keeps everything its finished steps did.
//! A step whose read the tracker refused or did not answer is kept by name, beside how the pass
//! ended, until the next run of the pass ends, and the pass goes on with the steps after it: one
//! failing read never keeps the others from being made, and the next pass reads it again. A step
//! that reads on top of another runs only once that step ran to its end in the same pass, so that
//! it never moves past what that step left unread: when that step failed, the step is not run
//! and is kept as unread beside it; when that step has not run yet, because the pass started where
//! the last one stopped, the step is only left for the next pass, which reaches that step first.
//! A limit on the token and a refused token stop the pass instead, unless the reader replaced the
//! refused one by then.

pub(crate) mod cursor;
pub(crate) mod logins;

use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::member::Role;
use yw_domain::message::{Author, Importance, Recipients};
use yw_domain::settings::{ProjectSettings, TrackerSettings};
use yw_domain::tracker::{
    PASS_HOLD, PassStop, StopReason, TokenAllowance, TrackerPass, resume_order,
};

use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{
    Allowance, Clock, EventNotifier, IdGen, Store, TokenStamp, TrackerCredentials, TrackerError,
    UsableToken,
};
use crate::publishing::from_credentials;
use crate::records::MemberRecord;
use crate::tracker_token::TrackerToken;
use crate::use_cases::writing::{Posted, SystemPost, system_body};
use crate::work::Work;

/// What stops a step: the tracker's answer, or a fault of yw's own.
#[derive(Debug)]
pub(crate) enum StepFault {
    /// The tracker did not answer the read.
    Tracker(TrackerError),
    /// The store or a rule refused what the step found.
    App(AppError),
}

impl From<TrackerError> for StepFault {
    fn from(error: TrackerError) -> Self {
        Self::Tracker(error)
    }
}

impl From<AppError> for StepFault {
    fn from(error: AppError) -> Self {
        Self::App(error)
    }
}

impl From<crate::ports::StoreError> for StepFault {
    fn from(error: crate::ports::StoreError) -> Self {
        Self::App(AppError::Store(error))
    }
}

/// What a step may return.
pub(crate) type StepResult = Result<(), StepFault>;

/// Whether the tracker's answer `error` ends the whole step rather than the one read it answered:
/// a refused token, and a limit on it, under which no other read would be answered either. A step
/// that reads many things on its own keeps any other failed read as unread and goes on.
pub(crate) const fn ends_the_step(error: &TrackerError) -> bool {
    matches!(
        error,
        TrackerError::TokenRefused(_) | TrackerError::RateLimited { .. }
    )
}

/// One step of a pass: a read of one thing from the tracker and the transactions that store what
/// it found.
#[async_trait]
pub(crate) trait PassStep: Send + Sync {
    /// The name the step is stored and shown under, such as `issues acme/widgets`.
    fn name(&self) -> String;

    /// The name of the step whose findings this one reads on top of, if any. Unless that step ran
    /// to its end earlier in the same pass, this one is not run, and the next pass reads it; it is
    /// kept as unread when that step failed.
    fn relies_on(&self) -> Option<String> {
        None
    }

    /// Runs the step.
    async fn run(&self, run: &mut PassRun<'_>) -> StepResult;
}

/// A pass that reads the tracker under the reader's token: its name and its steps.
pub(crate) trait ReadingPass: Send + Sync {
    /// Which pass it is.
    fn pass(&self) -> TrackerPass;

    /// Its steps over a project whose tracker is `tracker`, in the order a pass takes them.
    fn steps(&self, tracker: &TrackerSettings) -> Vec<Box<dyn PassStep + '_>>;
}

/// What a step reads with: the project, its settings, the reader and their token, and what the
/// tracker said is left of the token's allowance.
pub(crate) struct PassRun<'a> {
    /// The project.
    pub(crate) project: ProjectId,
    /// Its settings.
    pub(crate) settings: &'a ProjectSettings,
    /// Its tracker's settings.
    pub(crate) tracker: &'a TrackerSettings,
    /// The member who reads the tracker for it.
    pub(crate) reader: &'a MemberRecord,
    /// Their token, as they stored it when the step began.
    pub(crate) token: TrackerToken,
    /// Which stored token it is, the one a refusal of it marks.
    stamp: TokenStamp,
    /// When the pass started.
    pub(crate) started: OffsetDateTime,
    allowance: TokenAllowance,
    unread: Vec<String>,
}

impl PassRun<'_> {
    /// Keeps that the tracker did not answer the read of `what`.
    pub(crate) fn could_not_read(&mut self, what: String) {
        self.unread.push(what);
    }

    /// Whether the token the step runs under is still the reader's, as `credentials` know it: a
    /// step asks before each write it makes in the reader's name.
    pub(crate) async fn token_still_usable(
        &self,
        credentials: &dyn TrackerCredentials,
    ) -> Result<bool, AppError> {
        credentials
            .is_still_usable(self.project, self.reader.id, &self.stamp)
            .await
            .map_err(from_credentials)
    }

    /// Keeps what an answer said is left of the token's allowance.
    pub(crate) fn spent(&mut self, allowance: Allowance) {
        self.allowance = self.allowance.answered(allowance.rest, allowance.graphql);
    }
}

/// How one run of a pass over a project ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PassEnd {
    /// The project names no tracker, or another run holds it.
    Skipped,
    /// It ran every step.
    Ran,
    /// It stopped before its end.
    Stopped(PassStop),
}

/// How a run ended, as it is kept.
struct Ending<'a> {
    /// How it stopped before its end, if it did.
    stopped: Option<&'a PassStop>,
    /// What is left of the reader's allowance, once a read said.
    allowance: Option<&'a TokenAllowance>,
    /// The reads the tracker did not answer.
    unread: &'a [String],
}

/// What one run of a reading pass over every project served here did.
#[derive(Debug, Default)]
pub struct PassesReport {
    /// How many projects that name a tracker were read.
    pub projects: usize,
    /// How many of them stopped before the end of their pass.
    pub stopped: usize,
    /// The projects the pass failed in, each with why; the others were read all the same.
    pub failed: Vec<(ProjectId, AppError)>,
}

/// Runs reading passes over projects, as the module says.
pub(crate) struct ReaderPasses {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
    credentials: Arc<dyn TrackerCredentials>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
}

impl ReaderPasses {
    /// Builds the frame, its passes reading under the members' tokens as `credentials` know them.
    pub(crate) fn new(deps: &Dependencies, credentials: Arc<dyn TrackerCredentials>) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
            credentials,
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// One run of `job` over every project served here, each on its own: a project the run fails in
    /// is in the report, and the others are read all the same.
    ///
    /// # Errors
    /// [`AppError::Store`] when the projects cannot be listed.
    pub(crate) async fn run_all(&self, job: &dyn ReadingPass) -> Result<PassesReport, AppError> {
        let mut report = PassesReport::default();
        let mut tx = self.store.read().await?;
        let projects = tx.live_project_ids().await?;
        drop(tx);
        for project in projects {
            match self.run(job, project).await {
                Ok(PassEnd::Skipped) => {}
                Ok(PassEnd::Ran) => report.projects += 1,
                Ok(PassEnd::Stopped(_)) => {
                    report.projects += 1;
                    report.stopped += 1;
                }
                Err(error) if error.takes_no_changes() => {}
                Err(error) => report.failed.push((project, error)),
            }
        }
        Ok(report)
    }

    /// One run of `job` over `project`.
    ///
    /// # Errors
    /// [`AppError`] when the store fails, or a step's findings cannot be stored; the hold is let go
    /// all the same, and the next run starts from its first step. [`AppError::ProjectMoved`] or
    /// [`AppError::ProjectEnds`] when the project stopped taking changes meanwhile: nothing more of
    /// it is stored, the hold and the stop included.
    pub(crate) async fn run(
        &self,
        job: &dyn ReadingPass,
        project: ProjectId,
    ) -> Result<PassEnd, AppError> {
        let pass = job.pass();
        let now = self.clock.now();
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        let settings = work.project_settings(&self.hot_rules).await?;
        let Some(tracker) = settings.tracker().cloned() else {
            work.commit_quietly().await?;
            return Ok(PassEnd::Skipped);
        };
        if !work
            .take_tracker_lease(project, pass, now, now + PASS_HOLD)
            .await?
        {
            work.commit_quietly().await?;
            return Ok(PassEnd::Skipped);
        }
        let last_stop = work
            .tracker_pass(project, pass)
            .await?
            .and_then(|record| record.stopped);
        let reader = work
            .member_by_handle(project, tracker.reader())
            .await?
            .filter(MemberRecord::is_present);
        work.commit_quietly().await?;
        let resume_at = last_stop.as_ref().and_then(|stop| stop.resume_at.clone());
        let token = match &reader {
            Some(reader) => self
                .credentials
                .usable_token(project, reader.id)
                .await
                .map_err(from_credentials)?,
            None => None,
        };
        let (Some(reader), Some(token)) = (reader, token) else {
            let stop = PassStop {
                reason: StopReason::NoReaderToken,
                at: now,
                resume_at,
            };
            let ending = Ending {
                stopped: Some(&stop),
                allowance: None,
                unread: &[],
            };
            self.end(project, pass, &ending, &tracker).await?;
            return Ok(PassEnd::Stopped(stop));
        };
        let allowance = self.allowance(project, reader.id).await?;
        let mut run = PassRun {
            project,
            settings: &settings,
            tracker: &tracker,
            reader: &reader,
            token: token.token,
            stamp: token.stamp,
            started: now,
            allowance,
            unread: Vec::new(),
        };
        let steps = job.steps(&tracker);
        let names: Vec<String> = steps.iter().map(|step| step.name()).collect();
        let mut outcome = Ok(None);
        let mut finished: BTreeSet<String> = BTreeSet::new();
        for name in resume_order(&names, resume_at.as_ref()) {
            let Some(step) = steps.iter().find(|step| step.name() == name) else {
                continue;
            };
            if let Some(on) = step.relies_on() {
                if run.unread.contains(&on) {
                    run.could_not_read(name);
                    continue;
                }
                if !finished.contains(&on) {
                    continue;
                }
            }
            match self.renew_token(&mut run).await {
                Ok(true) => {}
                Ok(false) => {
                    outcome = Ok(Some(self.stop(StopReason::NoReaderToken, &name)));
                    break;
                }
                Err(error) => {
                    outcome = Err((error, name));
                    break;
                }
            }
            if run.allowance.reading_low(self.clock.now()) {
                outcome = Ok(Some(self.stop(StopReason::ReaderAllowance, &name)));
                break;
            }
            match step.run(&mut run).await {
                Ok(()) => {
                    finished.insert(name);
                }
                Err(StepFault::App(error)) => {
                    outcome = Err((error, name));
                    break;
                }
                Err(StepFault::Tracker(error)) => {
                    match self.tracker_fault(&mut run, error, &name).await {
                        Ok(None) => {}
                        Ok(Some(stop)) => {
                            outcome = Ok(Some(stop));
                            break;
                        }
                        Err(error) => {
                            outcome = Err((error, name));
                            break;
                        }
                    }
                }
            }
        }
        let allowance = run.allowance;
        let unread = run.unread;
        match outcome {
            Ok(stop) => {
                let ending = Ending {
                    stopped: stop.as_ref(),
                    allowance: Some(&allowance),
                    unread: &unread,
                };
                self.end(project, pass, &ending, &tracker).await?;
                Ok(stop.map_or(PassEnd::Ran, PassEnd::Stopped))
            }
            Err((error, step)) if error.takes_no_changes() => {
                tracing::debug!(project = %project, step, "the project stopped taking changes while it was read");
                Err(error)
            }
            Err((error, step)) => {
                tracing::warn!(error = ?error, step, "a tracker reading step failed");
                let ending = Ending {
                    stopped: None,
                    allowance: Some(&allowance),
                    unread: &unread,
                };
                self.end(project, pass, &ending, &tracker).await?;
                Err(error)
            }
        }
    }

    /// What the tracker last said is left of the reader's token's allowance.
    async fn allowance(
        &self,
        project: ProjectId,
        reader: MemberId,
    ) -> Result<TokenAllowance, AppError> {
        let mut read = self.store.read().await?;
        Ok(read
            .tracker_allowance(project, reader)
            .await?
            .unwrap_or_else(|| TokenAllowance::fresh(reader)))
    }

    /// The stop of a pass for `reason`, the next pass starting from `step`.
    fn stop(&self, reason: StopReason, step: &str) -> PassStop {
        PassStop {
            reason,
            at: self.clock.now(),
            resume_at: Some(step.to_owned()),
        }
    }

    /// Puts the run under the token the reader stores now; answers whether they store a usable one.
    async fn renew_token(&self, run: &mut PassRun<'_>) -> Result<bool, AppError> {
        let stored = self
            .credentials
            .usable_token(run.project, run.reader.id)
            .await
            .map_err(from_credentials)?;
        let Some(UsableToken { token, stamp }) = stored else {
            return Ok(false);
        };
        run.token = token;
        run.stamp = stamp;
        Ok(true)
    }

    /// What follows when the tracker did not answer a read of `step`: a refused token is marked
    /// so and stops the pass as having none, unless the reader stored another since, when the step
    /// is kept as a read not answered and the next one runs under the new token; a limit
    /// pauses the token and stops the pass as out of allowance; any other answer, one
    /// [`ends_the_step`] does not name, is logged and kept as a read not answered, and stops
    /// nothing.
    async fn tracker_fault(
        &self,
        run: &mut PassRun<'_>,
        error: TrackerError,
        step: &str,
    ) -> Result<Option<PassStop>, AppError> {
        let now = self.clock.now();
        match error {
            TrackerError::TokenRefused(reason) => {
                self.credentials
                    .mark_token_refused(run.project, run.reader.id, &run.stamp, now, reason)
                    .await
                    .map_err(from_credentials)?;
                let refused = run.stamp.clone();
                if self.renew_token(run).await? && run.stamp != refused {
                    run.could_not_read(step.to_owned());
                    return Ok(None);
                }
                Ok(Some(self.stop(StopReason::NoReaderToken, step)))
            }
            TrackerError::RateLimited {
                retry_after,
                secondary,
            } => {
                run.allowance = run.allowance.paused(now, retry_after, secondary);
                Ok(Some(self.stop(StopReason::ReaderAllowance, step)))
            }
            other @ (TrackerError::Refused { .. }
            | TrackerError::Transient { .. }
            | TrackerError::TimedOut) => {
                tracing::warn!(error = %other, step, "the tracker did not answer a reading step");
                run.could_not_read(step.to_owned());
                Ok(None)
            }
        }
    }

    /// Ends the run: lets the hold go, keeps how it stopped, what it could not read and what is
    /// left of the allowance, and tells the reader and the admins when this run starts an outage
    /// of the reader's token.
    async fn end(
        &self,
        project: ProjectId,
        pass: TrackerPass,
        ending: &Ending<'_>,
        tracker: &TrackerSettings,
    ) -> Result<(), AppError> {
        let stopped = ending.stopped;
        let now = self.clock.now();
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        let outage = stopped.is_some_and(|stop| stop.reason == StopReason::NoReaderToken);
        let mut told = false;
        for known in TrackerPass::ALL {
            let in_outage = work
                .tracker_pass(project, known)
                .await?
                .and_then(|record| record.stopped)
                .is_some_and(|stop| stop.reason == StopReason::NoReaderToken);
            told |= in_outage;
        }
        work.end_tracker_pass(project, pass, now, stopped, ending.unread)
            .await?;
        if let Some(allowance) = ending.allowance {
            work.put_tracker_allowance(project, allowance).await?;
        }
        if outage && !told {
            self.tell_outage(&mut work, project, tracker, now).await?;
        }
        work.commit(&*self.notifier).await
    }

    /// Tells the reader and every admin that the reader has no token yw can use.
    async fn tell_outage(
        &self,
        work: &mut Work,
        project: ProjectId,
        tracker: &TrackerSettings,
        now: OffsetDateTime,
    ) -> Result<(), AppError> {
        let members = work.members(project).await?;
        let reader = tracker.reader();
        let to: BTreeSet<MemberId> = members
            .iter()
            .filter(|member| member.is_present())
            .filter(|member| member.role == Role::Admin || member.handle == *reader)
            .map(|member| member.id)
            .collect();
        if to.is_empty() {
            return Ok(());
        }
        let lead = format!(
            "yw stopped reading GitHub for this project: its tracker reader, {reader}, has no GitHub token yw can use. Until {reader} stores one with yw tracker token set, nothing that changes on GitHub reaches yw. An admin can also name another reader in the project's tracker settings."
        );
        SystemPost {
            ids: Posted::next(&*self.ids),
            subject: "The tracker's reader has no usable token".to_owned(),
            item: None,
            on_behalf_of: Author::System,
            to: Recipients::Members(to),
            body: system_body(&lead, None)?,
            importance: Importance::High,
            ack_required: false,
        }
        .send(work, now)
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod moved_tests;

#[cfg(test)]
mod token_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RefusedReason;

    #[test]
    fn only_a_refused_token_and_a_limit_end_the_step() {
        let rows = [
            (TrackerError::TokenRefused(RefusedReason::Refused), true),
            (
                TrackerError::RateLimited {
                    retry_after: None,
                    secondary: false,
                },
                true,
            ),
            (
                TrackerError::Refused {
                    reason: "Not Found".to_owned(),
                },
                false,
            ),
            (
                TrackerError::Transient {
                    reason: "Bad Gateway".to_owned(),
                },
                false,
            ),
            (TrackerError::TimedOut, false),
        ];
        for (error, ends) in rows {
            assert_eq!(ends_the_step(&error), ends, "{error:?}");
        }
    }
}
