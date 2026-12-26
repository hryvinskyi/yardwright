//! What this machine keeps of a run: the run itself, written after each piece of its work, so a run
//! picked up again does the work of the state it stopped in; a log of its steps; and what its
//! agents and checks read and printed.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::sync::watch;

use yw_client::api::{ItemFile, OwnedClaim};
use yw_client::private_file::{self, Principal};
use yw_domain::commit::CommitSha;
use yw_domain::ids::{HoldId, ItemId, SessionId};
use yw_domain::item::ExternalRef;
use yw_domain::run::RunReport;
use yw_domain::run::output::OutputStage;
use yw_run::{PublicationAttempt, PublicationTarget, RunKey, Workplace};
use yw_run_local::{
    HOOKS_SEEN, Outputs, Progress, RunSettings, StageEvent, StageMetric, StageResult,
};

use super::lock::release_named;
use super::steps::StepLog;

#[path = "opened_tree.rs"]
mod opened_tree;
#[path = "pending.rs"]
mod pending;
#[path = "review_look.rs"]
mod review_look;
pub(super) use opened_tree::{Opened, OpenedHold, OpenedStage, Removal};
pub(super) use pending::{PendingCode, PendingNotice, PublicationPending};

/// A run, and what its work needs from the item and the checkout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The item's title when the run started.
    pub title: String,
    /// What the item said then.
    pub text: String,
    /// The files it had then, but for those removed from it since.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<ItemFile>,
    /// The checkout the run works for.
    pub checkout: PathBuf,
    /// The areas its claim declares.
    pub areas: Vec<String>,
    /// The run.
    pub progress: Progress,
    /// The tree successfully created before the run received its claim.
    #[serde(default)]
    pub preparing_tree: Option<Workplace>,
    /// The original registered pool slot, retained while waiting for an answer.
    #[serde(default)]
    pub lease: Option<super::lease::Lease>,
    /// The effective local settings and resolved hosts saved before preparation.
    #[serde(default)]
    pub policy: Option<Policy>,
    /// Whether the server was told where the run's work stands: its pull request recorded on the
    /// claim, the claim released, or the agent's questions put on the item.
    pub told: bool,
    /// The hold that keeps the item from others while the run waits for an answer.
    #[serde(default)]
    pub hold: Option<HoldId>,
    /// A remote answer saved before resuming the run or lifting its question hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_answer: Option<RemoteAnswer>,
    /// The related items' existing claims, in order of selection.
    #[serde(default)]
    pub related: Vec<LinkedClaim>,
    /// The original claim on the primary item, after claiming.
    #[serde(default)]
    pub primary: Option<LinkedClaim>,
    /// The run's session, recorded before requesting a claim.
    #[serde(default)]
    pub claim_session: Option<SessionId>,
    /// A claim request was started and its outcome has yet to be recorded.
    #[serde(default)]
    pub claim_in_flight: bool,
    /// Proof that this run took the claim rather than borrowing a member's existing one.
    #[serde(default)]
    pub primary_ownership: Option<OwnedClaim>,
    /// The normalized repository and base selected before the run began work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<Destination>,
    /// The last durable mutation boundary and immutable checked target.
    #[serde(default)]
    pub publication: Option<PublicationAttempt>,
    /// The pull request as it was last published, while the agent works on what its checks refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standing: Option<PublicationAttempt>,
    /// The commit the pull request showed when work on it was taken up again, where that is the
    /// forge's merge of the published one and the base.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<CommitSha>,
    /// What the run left on its branch when its work on the open pull request ended before it was
    /// published, until it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<KeptWork>,
    /// The earlier publications whose text the pull request can still have.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text_of: Vec<PublicationTarget>,
    /// What the forge's checks said of the published commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ci: Option<CiRecord>,
    /// Claims that have acknowledged the pull request.
    #[serde(default)]
    pub acknowledged: BTreeSet<ItemId>,
    /// Claims that have been settled after merge or closure.
    #[serde(default)]
    pub settled: BTreeSet<ItemId>,
    /// Whether a confirmed creation's optional label was added.
    #[serde(default)]
    pub labeled: bool,
    /// A recoverable publication or handoff failure.
    #[serde(default)]
    pub pending: Option<PublicationPending>,
    /// A failed poll, tracked independently of unfinished publication work.
    #[serde(default)]
    pub status_read_failure: Option<PendingNotice>,
    /// Stage attempts, saved with their state transitions.
    #[serde(default)]
    pub stages: Vec<StageMetric>,
    /// Marks records whose failure descriptions exclude child process output.
    #[serde(default)]
    pub safe_diagnostics: bool,
    /// Whether a terminal run still has a standalone tree to save or remove.
    #[serde(default)]
    pub cleanup_pending: bool,
}

/// Work of a run that its open pull request does not show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptWork {
    /// The commit the run's branch stood at.
    pub head: CommitSha,
    /// The commit the pull request showed, which the work is on top of.
    pub on: CommitSha,
    /// Whether it is work on what the run was told and had not ended: that is published also when
    /// the agent finds nothing left to do.
    pub owed: bool,
    /// Whether the run brings the base in now, for its person to have on the pull request. That takes
    /// this work along, and no longer does once the run ended without it.
    #[serde(default)]
    pub goes_along: bool,
}

impl KeptWork {
    /// Whether it stays off the pull request until something is added to it.
    pub const fn stays_off(&self) -> bool {
        !self.owed && !self.goes_along
    }
}

/// The wait for the forge's checks on one published commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiRecord {
    /// The commit the run published.
    pub head: CommitSha,
    /// The commit the forge made of the published one and the base, which the checks judge since.
    #[serde(default)]
    pub with_base: Option<CommitSha>,
    /// Whether the forge was asked for that merge. It can make it at any time from then on.
    #[serde(default)]
    pub base_asked: bool,
    /// How the last wait ended; none while one goes on.
    pub outcome: Option<CiOutcome>,
    /// How many times refused or cancelled jobs were started again on this commit.
    pub reruns: u32,
    /// The jobs that were, so their old answer no longer counts.
    pub restarted: BTreeSet<u64>,
    /// Whether the repository's comment for this commit is on the pull request.
    pub commented: bool,
}

impl CiRecord {
    pub fn of(head: CommitSha) -> Self {
        Self {
            head,
            with_base: None,
            base_asked: false,
            outcome: None,
            reruns: 0,
            restarted: BTreeSet::new(),
            commented: false,
        }
    }

    /// Follows the checks of `head`, which holds the published commit and the base, from here on.
    pub fn go_on_with(&mut self, head: CommitSha) {
        *self = Self {
            with_base: Some(head),
            ..Self::of(self.head.clone())
        };
    }
}

/// How a wait for the forge's checks ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CiOutcome {
    /// Every check accepted the commit.
    Accepted,
    /// One refused it.
    Refused,
    /// One ended without judging it.
    Interrupted,
    /// They did not all answer in time.
    TimedOut,
    /// The branch is at a commit the run did not publish.
    OtherCommit,
}

/// The forge destination retained across rebases and retries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Destination {
    pub repository: String,
    pub base: String,
}

impl Destination {
    pub fn new(repository: &str, base: &str) -> Self {
        Self {
            repository: repository.to_owned(),
            base: base.to_owned(),
        }
    }

    pub fn matches(&self, repository: &str, base: &str) -> bool {
        self.repository == repository && self.base == base
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedClaim {
    pub item: ItemId,
    pub issue: Option<ExternalRef>,
    #[serde(with = "time::serde::rfc3339")]
    pub claimed_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct RemoteAnswer {
    /// The question turn to which this answer belongs.
    pub turn: u32,
    /// The raw reply. The journal stores it privately before the hold changes.
    pub text: String,
}

impl Record {
    /// The item the run is an attempt at.
    pub const fn item(&self) -> ItemId {
        self.progress.run.item()
    }

    pub fn stage(&mut self, event: StageEvent) {
        match event {
            StageEvent::Started(metric) => {
                self.interrupt_stage();
                self.stages.push(metric);
            }
            StageEvent::Finished(metric) => {
                if let Some(last) = self.stages.last_mut()
                    && last.result == StageResult::Running
                    && last.stage == metric.stage
                {
                    *last = metric;
                } else {
                    self.stages.push(metric);
                }
            }
        }
    }

    pub fn interrupt_stage(&mut self) {
        if let Some(stage) = self.stages.last_mut()
            && stage.result == StageResult::Running
        {
            stage.result = StageResult::Interrupted;
        }
    }
}

/// The trusted settings for an attempt, including the hosts actually selected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    /// The parsed settings, with the run's persisted limits.
    pub settings: RunSettings,
    /// Whether the run's member chose its base when it started, in place of the settings' own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub base_chosen: bool,
    /// The host chosen to implement.
    pub implementer: String,
    /// The host chosen to review.
    pub reviewer: String,
    /// Opaque identities of the isolated profiles used by the selected programs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub isolations: BTreeMap<String, String>,
}

/// The latest report of the run this machine made for the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastReport {
    /// What it says, with its number.
    pub report: RunReport,
    /// What became of it.
    pub fate: ReportFate,
}

/// What became of a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportFate {
    /// The server has not answered it.
    Unheard,
    /// The server keeps it.
    Taken,
    /// The server refused it, and would again.
    Refused,
}

/// The directory of one run.
#[derive(Debug, Clone)]
pub struct Journal {
    key: RunKey,
    dir: PathBuf,
    principal: Principal,
    /// The run as this journal and its clones last wrote it.
    written: watch::Sender<Option<Record>>,
    steps: Arc<StepLog>,
}

const RUN: &str = "run.json";
const REPORT: &str = "report.json";
const LOG: &str = "activity";
const CHANGES: &str = "changes.unheard";
const DRIVER: &str = "driver";

/// How long after a look at who holds a run the next one is.
const AGAIN: Duration = Duration::from_millis(50);

/// The hold of the one process that does a run's work, kept until it is dropped.
#[derive(Debug)]
pub struct Driving {
    file: File,
    steps: Arc<StepLog>,
}

impl Drop for Driving {
    fn drop(&mut self) {
        self.steps.release();
        release_named(&self.file);
    }
}

impl Journal {
    /// The hold on doing the run's work, for this process; none while another process holds it.
    /// The process's id is written in it for `yw run stop` to find.
    ///
    /// # Errors
    /// When the hold's file cannot be opened or written.
    pub fn drive(&self) -> io::Result<Option<Driving>> {
        self.lock(Some(std::process::id()))
    }

    /// The hold [`Journal::drive`] gives. A process that only settles the run, which says so to
    /// nobody and is soon done, is waited for until `patience` is over.
    ///
    /// # Errors
    /// When the hold's file cannot be opened or written.
    pub async fn drive_within(&self, patience: Duration) -> io::Result<Option<Driving>> {
        self.lock_within(Some(std::process::id()), patience).await
    }

    /// The hold [`Journal::settle`] gives, waited for as [`Journal::drive_within`] waits.
    ///
    /// # Errors
    /// When the hold's file cannot be opened or written.
    pub async fn settle_within(&self, patience: Duration) -> io::Result<Option<Driving>> {
        self.lock_within(None, patience).await
    }

    async fn lock_within(
        &self,
        driver: Option<u32>,
        patience: Duration,
    ) -> io::Result<Option<Driving>> {
        let from = Instant::now();
        loop {
            let driving = self.lock(driver)?;
            if driving.is_some() || self.driver().is_some() || from.elapsed() >= patience {
                return Ok(driving);
            }
            tokio::time::sleep(AGAIN).await;
        }
    }

    /// Locks settlement without advertising a driver that can receive a stop signal.
    pub fn settle(&self) -> io::Result<Option<Driving>> {
        self.lock(None)
    }

    fn lock(&self, driver: Option<u32>) -> io::Result<Option<Driving>> {
        let mut file = self.driver_file()?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error),
        }
        // A process that ended its work left nothing in it.
        let cut_off = file.metadata()?.len() > 0;
        file.set_len(0)?;
        if let Some(pid) = driver {
            writeln!(file, "{pid}")?;
            self.end_unseen(|stage| stage != OutputStage::Opening);
        }
        // Another process may have written the run since this one last did.
        self.written.send_replace(None);
        self.steps.hold(cut_off);
        Ok(Some(Driving {
            file,
            steps: Arc::clone(&self.steps),
        }))
    }

    /// Nobody saw the programs end that an earlier process left without an end at the stages `of`
    /// says. The process that has those stages in hand now notes it before it starts others.
    pub fn end_unseen(&self, of: impl Fn(OutputStage) -> bool) {
        if let Err(error) = Outputs::of(&self.records()).end_unseen(of) {
            tracing::debug!(%error, "the programs of an earlier process could not be ended");
        }
    }

    /// Whether a process is still at what was started at `stage`, of a run that one works on when
    /// `is_driven`.
    pub fn is_at_work(&self, stage: OutputStage, is_driven: bool) -> bool {
        match stage {
            OutputStage::Opening => self.is_opened_held(),
            OutputStage::Preparing
            | OutputStage::Implementing
            | OutputStage::Checking
            | OutputStage::Reviewing
            | OutputStage::Publishing => is_driven,
        }
    }

    /// The id of the process doing the run's work now; none when no process is.
    pub fn driver(&self) -> Option<u32> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(self.dir.join(DRIVER))
            .ok()?;
        match file.try_lock() {
            Err(TryLockError::WouldBlock) => fs::read_to_string(self.dir.join(DRIVER))
                .ok()
                .and_then(|text| text.trim().parse().ok()),
            Ok(()) | Err(TryLockError::Error(_)) => None,
        }
    }

    /// The file `name` of the run, which is there to be locked.
    fn lock_file(&self, name: &str) -> io::Result<File> {
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(self.dir.join(name))
    }

    fn driver_file(&self) -> io::Result<File> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)?;
        fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))?;
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .truncate(false)
            .open(self.dir.join(DRIVER))
    }

    /// The journal of `key` among the runs in `runs`, whether it exists or not.
    pub fn of(runs: &Path, key: &RunKey, principal: Principal) -> Self {
        let dir = runs.join(key.as_str());
        Self {
            key: key.clone(),
            steps: Arc::new(StepLog::of(&dir)),
            dir,
            principal,
            written: watch::Sender::new(None),
        }
    }

    /// The journals of every run in `runs`, by their keys.
    pub fn all(runs: &Path, principal: &Principal) -> Vec<Self> {
        let mut keys: Vec<RunKey> = fs::read_dir(runs)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter_map(|entry| RunKey::parse(&entry.file_name().to_string_lossy()).ok())
                    .collect()
            })
            .unwrap_or_default();
        keys.sort();
        keys.iter()
            .map(|key| Self::of(runs, key, principal.clone()))
            .filter(|journal| journal.dir.join(RUN).is_file())
            .collect()
    }

    /// The journals of `key` in every project's runs under the state directory `state`: a key is
    /// random, so it names one run on this machine.
    pub fn all_under(state: &Path, key: &RunKey, principal: Principal) -> Vec<Self> {
        fs::read_dir(state.join("runs"))
            .map(|projects| {
                projects
                    .filter_map(Result::ok)
                    .map(|project| Self::of(&project.path(), key, principal.clone()))
                    .filter(|journal| journal.dir.is_dir())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The run it is of.
    pub fn key(&self) -> &RunKey {
        &self.key
    }

    /// The run as it was last written.
    ///
    /// # Errors
    /// An [`io::Error`] when it cannot be read, or is not a run.
    pub fn read(&self) -> io::Result<Record> {
        let text = private_file::read(&self.dir.join(RUN), &self.principal)
            .map_err(io::Error::other)?
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        serde_json::from_str(&text)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    /// Writes the run in one step, private to its user: it holds what the item says. What the run
    /// came to since it was last written becomes its steps.
    ///
    /// # Errors
    /// An [`io::Error`] when it cannot be written.
    pub fn write(&self, record: &Record) -> io::Result<()> {
        let before = self.written.borrow().clone().or_else(|| self.read().ok());
        self.write_private(RUN, record)?;
        self.steps.follow(before.as_ref(), record);
        self.written.send_replace(Some(record.clone()));
        Ok(())
    }

    /// The run each time this journal or a clone of it writes it: the latest alone, and none before
    /// the first.
    pub fn written(&self) -> watch::Receiver<Option<Record>> {
        self.written.subscribe()
    }

    /// What the run did, step by step.
    pub fn steps(&self) -> &Arc<StepLog> {
        &self.steps
    }

    /// The latest report made for the server; none when there was none, or it cannot be read.
    pub fn last_report(&self) -> Option<LastReport> {
        let text = private_file::read(&self.dir.join(REPORT), &self.principal).ok()??;
        serde_json::from_str(&text).ok()
    }

    /// Writes down a report made for the server.
    ///
    /// # Errors
    /// An [`io::Error`] when it cannot be written.
    pub fn write_report(&self, report: &LastReport) -> io::Result<()> {
        self.write_private(REPORT, report)
    }

    /// How many processes in a row ended before git could tell them what the run changed, while the
    /// server has yet to hear of that; none when it has not.
    pub fn unheard_changes(&self) -> Option<u32> {
        let ended = fs::read_to_string(self.dir.join(CHANGES)).ok()?;
        ended.parse().ok()
    }

    /// Notes what [`Journal::unheard_changes`] says from now on. A note that cannot be written is
    /// lost.
    pub fn note_changes(&self, unheard: Option<u32>) {
        if self.unheard_changes() == unheard {
            return;
        }
        let file = self.dir.join(CHANGES);
        let noted = match unheard {
            Some(ended) => private_file::write(&file, &ended.to_string(), &self.principal)
                .map_err(io::Error::other),
            None => fs::remove_file(file),
        };
        if let Err(error) = noted {
            tracing::debug!(%error, "what the server has yet to hear could not be noted");
        }
    }

    fn write_private(&self, name: &str, content: &impl Serialize) -> io::Result<()> {
        let text = serde_json::to_string_pretty(content).map_err(io::Error::other)?;
        private_file::write(&self.dir.join(name), &text, &self.principal)
            .map_err(io::Error::other)?;
        File::open(&self.dir)?.sync_all()
    }

    /// Adds a line to the run's log, with the time; a log that cannot be written loses the line.
    pub fn note(&self, line: &str) {
        let at = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .unwrap_or_default();
        let written = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(self.dir.join(LOG))
            // The lease monitor may append concurrently with the driver.
            .and_then(|mut log| log.write_all(format!("{at} {line}\n").as_bytes()));
        if let Err(error) = written {
            tracing::debug!(error = %error, "a run's log could not be written");
        }
    }

    /// The run's log.
    ///
    /// # Errors
    /// An [`io::Error`] when it cannot be read.
    pub fn log(&self) -> io::Result<String> {
        fs::read_to_string(self.dir.join(LOG))
    }

    /// Where its agents and checks keep what they read and printed.
    pub fn records(&self) -> PathBuf {
        self.dir.join("records")
    }

    /// Records that a hook ran at some point in the run.
    ///
    /// # Errors
    /// When it cannot be written.
    pub fn hooks_ran(&self) -> io::Result<()> {
        private_file::create(&self.records().join(HOOKS_SEEN), &self.principal)
            .map(|_| ())
            .map_err(io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_run_somebody_only_settles_is_waited_for_and_one_at_work_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let journal = || {
            let key = RunKey::parse("r-0123456789ab").unwrap();
            Journal::of(dir.path(), &key, Principal::from_env(&|_| None))
        };
        let long = Duration::from_secs(60);
        let settling = journal().settle().unwrap().unwrap();
        let settled = async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            drop(settling);
        };
        let waiting = journal();
        let (driving, ()) = tokio::join!(waiting.drive_within(long), settled);
        let driving = driving.unwrap().unwrap();

        let from = Instant::now();
        assert!(journal().drive_within(long).await.unwrap().is_none());
        assert!(from.elapsed() < long);
        drop(driving);
    }

    /// A program that is being started has every open file of this process until it begins.
    #[test]
    fn a_run_let_go_is_free_at_once_though_a_program_being_started_has_its_file_open() {
        let dir = tempfile::tempdir().unwrap();
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
        let driving = journal.drive().unwrap().unwrap();
        let _started = driving.file.try_clone().unwrap();
        drop(driving);
        assert!(journal.drive().unwrap().is_some());
    }
}
