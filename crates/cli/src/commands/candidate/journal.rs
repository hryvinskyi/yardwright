//! Where this machine keeps what it knows of the candidates of a repository. All worktrees of the repository
//! share it, and only its user may read it.

use std::fmt::{self, Write as _};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest as _, Sha256};

use yw_candidate::CandidateId;
use yw_client::git_dirs::GitDirs;
use yw_client::private_file::{self, Principal};

use super::record::{Record, VERSION};
use crate::context::Context;
use crate::failure::Failure;

const RECORD: &str = "candidate.json";
const LOCK: &str = "lock";

/// How many bytes of the digest of a repository's place name its directory.
const KEY: usize = 12;

/// What is kept of the candidates of one repository.
pub(super) struct Journals {
    dir: PathBuf,
    principal: Principal,
}

/// What is kept of one candidate.
pub(super) struct Journal {
    id: CandidateId,
    dir: PathBuf,
    principal: Principal,
}

/// Why nothing can be said of a candidate that something is kept of.
#[derive(Debug)]
pub(super) enum Unread {
    /// A newer yw may mean something else by it.
    Newer,
    /// It is not what yw wrote.
    Broken {
        /// The file.
        path: PathBuf,
        /// What is wrong with it.
        why: String,
    },
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Newer => f.write_str("it was checked by a newer yw"),
            Self::Broken { path, why } => write!(f, "{} cannot be read: {why}", path.display()),
        }
    }
}

/// The only part of a record that every version has in common.
#[derive(Deserialize)]
struct Shape {
    version: u32,
}

/// Holds that no other process checks a candidate of the repository, until it is dropped.
pub(super) struct OnlyCheck(File);

impl Drop for OnlyCheck {
    fn drop(&mut self) {
        if let Err(error) = self.0.unlock() {
            tracing::debug!(%error, "the lock of the candidates could not be let go");
        }
    }
}

impl Journals {
    /// Those of the repository of `dirs`.
    ///
    /// # Errors
    /// A [`Failure`] when the machine names no place for them.
    pub(super) fn of(dirs: &GitDirs, ctx: &Context) -> Result<Self, Failure> {
        let place = dirs.common_dir();
        let place = place.canonicalize().unwrap_or_else(|_| place.to_owned());
        let digest = Sha256::digest(place.as_os_str().as_bytes());
        let key = digest.iter().take(KEY).fold(String::new(), |mut key, one| {
            let _ = write!(key, "{one:02x}");
            key
        });
        Ok(Self {
            dir: ctx.locations()?.state_dir().join("candidates").join(key),
            principal: Principal::from_env(&|name| ctx.var(name)),
        })
    }

    /// Has this process be the only one that checks a candidate here.
    ///
    /// # Errors
    /// A [`Failure`] when another one does, or nothing can be written.
    pub(super) fn only_check(&self) -> Result<OnlyCheck, Failure> {
        let open = || {
            private_dir(&self.dir)?;
            OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(self.dir.join(LOCK))
        };
        let file = open().map_err(|error| not_kept(&error))?;
        match file.try_lock() {
            Ok(()) => Ok(OnlyCheck(file)),
            Err(fs::TryLockError::WouldBlock) => Err(Failure::refused(
                "candidate_check_runs",
                "Another candidate of this repository is being checked. Wait for it, or stop it.",
            )),
            Err(fs::TryLockError::Error(error)) => Err(not_kept(&error)),
        }
    }

    /// What is kept of the candidate called `id`, if anything is.
    pub(super) fn journal(&self, id: &CandidateId) -> Journal {
        Journal {
            id: id.clone(),
            dir: self.dir.join(id.as_str()),
            principal: self.principal.clone(),
        }
    }

    /// Everything that is kept, by the candidates' names.
    pub(super) fn all(&self) -> Vec<Journal> {
        let entries = fs::read_dir(&self.dir).into_iter().flatten();
        let names = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
        let mut ids: Vec<CandidateId> = names
            .filter_map(|name| CandidateId::try_from(name).ok())
            .collect();
        ids.sort_by(|one, other| one.as_str().cmp(other.as_str()));
        let kept = ids.iter().map(|id| self.journal(id));
        kept.filter(|journal| journal.record_file().is_file())
            .collect()
    }

    /// The one whose name begins with `start`.
    ///
    /// # Errors
    /// A [`Failure`] when there is none, or more than one.
    pub(super) fn beginning_with(&self, start: &str) -> Result<Journal, Failure> {
        let mut fitting = self.all();
        fitting.retain(|journal| journal.id.as_str().starts_with(start));
        if fitting.len() > 1 {
            let names: Vec<&str> = fitting.iter().map(|one| one.id.short()).collect();
            return Err(Failure::config(
                "candidate_ambiguous",
                format!(
                    "{start} begins the name of more than one candidate: {}.",
                    names.join(", ")
                ),
            ));
        }
        fitting.pop().ok_or_else(|| none_kept(start))
    }
}

impl Journal {
    /// What the candidate is known by.
    pub(super) fn id(&self) -> &CandidateId {
        &self.id
    }

    /// Where all that is kept of it is.
    pub(super) fn dir(&self) -> &Path {
        &self.dir
    }

    fn record_file(&self) -> PathBuf {
        self.dir.join(RECORD)
    }

    /// The directory `name` of what the commands of its trials print.
    pub(super) fn outputs(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// What is written down; none when nothing is.
    pub(super) fn read(&self) -> Option<Result<Record, Unread>> {
        let path = self.record_file();
        let broken = |why: String| Unread::Broken {
            path: path.clone(),
            why,
        };
        let text = match private_file::read(&path, &self.principal) {
            Ok(text) => text?,
            Err(error) => return Some(Err(broken(error.to_string()))),
        };
        let shape: Result<Shape, _> = serde_json::from_str(&text);
        Some(match shape {
            Ok(shape) if shape.version > VERSION => Err(Unread::Newer),
            Ok(_) => serde_json::from_str(&text).map_err(|error| broken(error.to_string())),
            Err(error) => Err(broken(error.to_string())),
        })
    }

    /// What is written down.
    ///
    /// # Errors
    /// A [`Failure`] when nothing is, or it cannot be read.
    pub(super) fn record(&self) -> Result<Record, Failure> {
        let read = self.read().ok_or_else(|| none_kept(self.id.short()))?;
        read.map_err(|unread| self.unread(&unread))
    }

    /// Deletes all that is kept of the candidate, the record last: as long as that is there, the rest can be
    /// named and deleted.
    ///
    /// # Errors
    /// Something cannot be deleted.
    pub(super) fn remove(&self) -> io::Result<()> {
        let record = self.record_file();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            if entry.path() == record {
                continue;
            }
            if entry.file_type()?.is_dir() {
                fs::remove_dir_all(entry.path())?;
            } else {
                fs::remove_file(entry.path())?;
            }
        }
        fs::remove_dir_all(&self.dir)
    }

    /// Writes `record` down.
    ///
    /// # Errors
    /// It cannot be written.
    pub(super) fn write(&self, record: &Record) -> io::Result<()> {
        let text = serde_json::to_string_pretty(record)?;
        private_file::write(&self.record_file(), &text, &self.principal).map_err(io::Error::other)
    }

    /// That nothing can be done with the candidate, because its record is `unread`.
    pub(super) fn unread(&self, unread: &Unread) -> Failure {
        let id = self.id.short();
        match unread {
            Unread::Newer => Failure::config(
                "newer_candidate_record",
                format!(
                    "Candidate {id} was checked by a newer yw. Update yw to read what came of it."
                ),
            ),
            Unread::Broken { .. } => unreadable(format!(
                "What is kept of candidate {id} is lost: {unread}. yw candidate remove {id} deletes it, and then the candidate can be checked again."
            )),
        }
    }
}

/// That a record says what no yw would have written, as `message` tells.
pub(super) fn unreadable(message: String) -> Failure {
    Failure::config("candidate_record_unreadable", message)
}

fn none_kept(start: &str) -> Failure {
    Failure::config(
        "no_candidate_record",
        format!(
            "No candidate that was checked here begins with {start}. yw candidate list names them."
        ),
    )
}

/// That the results of trials would be lost.
pub(super) fn not_kept(error: &io::Error) -> Failure {
    Failure::config(
        "candidate_not_kept",
        format!("What the trials show cannot be written down: {error}."),
    )
}

/// Deletes the directory `dir`, if it is there.
///
/// # Errors
/// Something in it cannot be deleted.
pub(super) fn clear(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        Ok(()) | Err(_) => Ok(()),
    }
}

fn private_dir(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}
