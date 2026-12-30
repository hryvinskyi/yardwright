//! What this machine keeps of a run: the run itself, written after each piece of its work, so a run
//! picked up again does the work of the state it stopped in; a log of its steps; and what its
//! agents and checks read and printed.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead as _, BufReader, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::sync::watch;

use yw_client::private_file::{self, Principal};
use yw_domain::run::RunReport;
use yw_domain::run::view::PictureDigest;
use yw_run::RunKey;
use yw_run_local::HOOKS_SEEN;

use self::envelope::{NewerRun, Unread, Written};
use self::record::Record;
use super::steps::StepLog;

#[path = "deletion.rs"]
mod deletion;
#[path = "driving.rs"]
pub(super) mod driving;
#[path = "envelope.rs"]
pub(super) mod envelope;
#[path = "opened_tree.rs"]
mod opened_tree;
#[path = "record.rs"]
pub(super) mod record;
#[path = "review_look.rs"]
mod review_look;
pub(super) use deletion::Deletion;
pub(super) use opened_tree::{Opened, OpenedHold, OpenedStage, Removal};

/// The latest report of the run this machine made for the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastReport {
    /// What it says, with its number.
    pub report: RunReport,
    /// What became of it.
    pub fate: ReportFate,
    /// The pictures of the run's story that the server waits for, as its last answer to a report named
    /// them, but for those it took since, refused for good, or will not get: their files are gone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wanted: Vec<PictureDigest>,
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

impl Journal {
    /// The file `name` of the run, which is there to be locked.
    fn lock_file(&self, name: &str) -> io::Result<File> {
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(self.dir.join(name))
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

    /// The journals of every run on the machine with the state directory `state`, whichever project it is of.
    pub fn on_this_machine(state: &Path, principal: &Principal) -> Vec<Self> {
        let projects = fs::read_dir(state.join("runs"));
        let projects = projects.into_iter().flatten().filter_map(Result::ok);
        projects
            .flat_map(|project| Self::all(&project.path(), principal))
            .collect()
    }

    /// The journals of all runs on the machine of this one, which is among them.
    pub fn beside(&self) -> Vec<Self> {
        // It is in the runs of its project, and those are in the runs of the state directory.
        let state = self.dir.ancestors().nth(3);
        state.map_or_else(Vec::new, |state| {
            Self::on_this_machine(state, &self.principal)
        })
    }

    /// The run it is of.
    pub fn key(&self) -> &RunKey {
        &self.key
    }

    /// The run as it was last written.
    ///
    /// # Errors
    /// [`Unread`] when it cannot be read, is not a run, or was written down by a newer yw.
    pub fn read(&self) -> Result<Record, Unread> {
        let text = private_file::read(&self.dir.join(RUN), &self.principal)
            .map_err(io::Error::other)
            .and_then(|text| text.ok_or_else(|| io::ErrorKind::NotFound.into()))
            .map_err(Unread::Broken)?;
        envelope::parse(&text)
    }

    /// When the run was last written; none before the first time.
    pub fn last_written(&self) -> Option<SystemTime> {
        let run = fs::metadata(self.dir.join(RUN)).ok()?;
        run.modified().ok()
    }

    /// The run, when a newer yw wrote it down. Whoever is to hold a run asks this first: to hold it
    /// is to settle what an earlier process left of its steps and outputs, in the form this yw
    /// knows.
    pub fn newer(&self) -> Option<NewerRun> {
        match self.read() {
            Err(Unread::Newer(newer)) => Some(newer),
            Ok(_) | Err(Unread::Broken(_)) => None,
        }
    }

    /// Writes the run in one step, private to its user: it holds what the item says. What the run
    /// came to since it was last written becomes its steps.
    ///
    /// # Errors
    /// An [`io::Error`] when it cannot be written.
    pub fn write(&self, record: &Record) -> io::Result<()> {
        let before = self.written.borrow().clone().or_else(|| self.read().ok());
        self.write_private(RUN, &Written::of(record))?;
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

    /// Whether the server still waits for pictures of the run's story.
    pub fn wants_pictures(&self) -> bool {
        !self.wanted_pictures().is_empty()
    }

    /// The pictures of the run's story that the server still waits for.
    pub fn wanted_pictures(&self) -> Vec<PictureDigest> {
        self.last_report().map_or_else(Vec::new, |last| last.wanted)
    }

    /// Writes down a report made for the server.
    ///
    /// # Errors
    /// An [`io::Error`] when it cannot be written.
    pub fn write_report(&self, report: &LastReport) -> io::Result<()> {
        self.write_private(REPORT, report)
    }

    /// When a process last had the run to tell the server of it, whatever came of that; none before the
    /// first report.
    pub fn last_told(&self) -> Option<SystemTime> {
        let report = fs::metadata(self.dir.join(REPORT)).ok()?;
        report.modified().ok()
    }

    /// Has [`Journal::last_told`] name this moment.
    pub fn note_telling(&self) {
        let report = OpenOptions::new().write(true).open(self.dir.join(REPORT));
        match report.and_then(|report| report.set_modified(SystemTime::now())) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                tracing::debug!(%error, run = %self.key, "the turn of a run could not be noted");
            }
            _ => {}
        }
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

    /// When the run was started, as the first line of its log says; `None` when that cannot be read.
    pub fn started_at(&self) -> Option<OffsetDateTime> {
        let log = File::open(self.dir.join(LOG)).ok()?;
        let mut first = String::new();
        BufReader::new(log).read_line(&mut first).ok()?;
        let (at, _) = first.split_once(' ')?;
        OffsetDateTime::parse(at, &Rfc3339).ok()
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
#[path = "envelope_tests.rs"]
mod envelope_tests;
