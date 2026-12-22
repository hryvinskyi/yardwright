//! What this machine keeps of a run: the run itself, written after each piece of its work, so a run
//! picked up again does the work of the state it stopped in; a log of its steps; and what its
//! agents and checks read and printed.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use yw_client::api::OwnedClaim;
use yw_client::private_file::{self, Principal};
use yw_domain::commit::CommitSha;
use yw_domain::ids::{HoldId, ItemId, SessionId};
use yw_domain::item::ExternalRef;
use yw_run::{PublicationAttempt, PublicationTarget, RunKey, Workplace};
use yw_run_local::{HOOKS_SEEN, Progress, RunSettings, StageEvent, StageMetric, StageResult};

#[path = "pending.rs"]
mod pending;
pub(super) use pending::{PendingCode, PendingNotice, PublicationPending};

/// A run, and what its work needs from the item and the checkout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The item's title when the run started.
    pub title: String,
    /// What the item said then.
    pub text: String,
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

/// The wait for the forge's checks on one published commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiRecord {
    /// The commit the run published.
    pub head: CommitSha,
    /// The commit the forge made of the published one and the base, which the checks judge since.
    #[serde(default)]
    pub with_base: Option<CommitSha>,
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
    /// The host chosen to implement.
    pub implementer: String,
    /// The host chosen to review.
    pub reviewer: String,
    /// Opaque identities of the isolated profiles used by the selected programs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub isolations: BTreeMap<String, String>,
}

/// The directory of one run.
#[derive(Debug, Clone)]
pub struct Journal {
    dir: PathBuf,
    principal: Principal,
}

const RUN: &str = "run.json";
const LOG: &str = "activity";
const DRIVER: &str = "driver";

/// The hold of the one process that does a run's work, kept until it is dropped.
#[derive(Debug)]
pub struct Driving {
    file: File,
}

impl Drop for Driving {
    fn drop(&mut self) {
        let _ = self.file.set_len(0);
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
        file.set_len(0)?;
        if let Some(pid) = driver {
            writeln!(file, "{pid}")?;
        }
        Ok(Some(Driving { file }))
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
        Self {
            dir: runs.join(key.as_str()),
            principal,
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

    /// Writes the run in one step, private to its user: it holds what the item says.
    ///
    /// # Errors
    /// An [`io::Error`] when it cannot be written.
    pub fn write(&self, record: &Record) -> io::Result<()> {
        let text = serde_json::to_string_pretty(record).map_err(io::Error::other)?;
        private_file::write(&self.dir.join(RUN), &text, &self.principal)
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
