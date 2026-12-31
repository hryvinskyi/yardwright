//! The directory of one process that this machine begins for something that was asked elsewhere. It outlives
//! both the process and whoever began it, and only its user can read it.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::marker::PhantomData;
use std::os::unix::fs::OpenOptionsExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use serde::Serialize;
use serde::de::DeserializeOwned;

use yw_client::state::{read_json, write_json_durably};

use super::kept::private_dir;
use super::lock::release;

const ORDER: &str = "order.json";
const STARTED: &str = "started";
const LOCK: &str = "lock";
pub(super) const WORD: &str = "word.json";
pub(super) const OUTPUT: &str = "output";

/// How long what is left of a process is kept.
const KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The directory of one process: what it is to do as a `K`, and how that went as a `W`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WorkDir<K, W> {
    path: PathBuf,
    holds: PhantomData<(K, W)>,
}

/// The hold on the directory: whoever has it is the process, or answers for it.
#[derive(Debug)]
pub(super) struct Hold(File);

impl Drop for Hold {
    fn drop(&mut self) {
        release(&self.0);
    }
}

impl<K, W> WorkDir<K, W> {
    /// The directory at `path`, whether it exists or not.
    pub(super) const fn at(path: PathBuf) -> Self {
        Self {
            path,
            holds: PhantomData,
        }
    }

    /// Where it is.
    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// Writes down what is to be done, before anything is begun for it.
    ///
    /// # Errors
    /// The file system's failure.
    pub(super) fn write(&self, kept: &K) -> io::Result<()>
    where
        K: Serialize,
    {
        private_dir(&self.path)?;
        write_json_durably(&self.path.join(ORDER), kept)?;
        sync(self.path.parent())
    }

    /// What is to be done; none when it is not written down here, or no longer.
    pub(super) fn kept(&self) -> Option<K>
    where
        K: DeserializeOwned,
    {
        read_json(&self.path.join(ORDER))
    }

    /// Marks that its process is begun, for good, before it is.
    ///
    /// # Errors
    /// [`io::ErrorKind::AlreadyExists`] when one was begun already; the file system's failure.
    pub(super) fn start(&self) -> io::Result<()> {
        private(OpenOptions::new().write(true).create_new(true))
            .open(self.path.join(STARTED))?
            .sync_all()?;
        sync(Some(&self.path))
    }

    /// Whether a process was begun for it.
    pub(super) fn is_started(&self) -> bool {
        self.path.join(STARTED).exists()
    }

    /// When a process was begun for it; none when none was.
    pub(super) fn started_at(&self) -> Option<SystemTime> {
        let started = fs::metadata(self.path.join(STARTED)).ok()?;
        started.modified().ok()
    }

    /// The hold on it; none while a process has it.
    ///
    /// # Errors
    /// The file system's failure, also when the directory is not there any more.
    pub(super) fn hold(&self) -> io::Result<Option<Hold>> {
        let file = private(OpenOptions::new().write(true).create(true).truncate(false))
            .open(self.path.join(LOCK))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Hold(file))),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    /// How it went; none until that is said.
    pub(super) fn word(&self) -> Option<W>
    where
        W: DeserializeOwned,
    {
        read_json(&self.path.join(WORD))
    }

    /// Says how it went.
    ///
    /// # Errors
    /// The file system's failure.
    pub(super) fn say(&self, word: &W) -> io::Result<()>
    where
        W: Serialize,
    {
        write_json_durably(&self.path.join(WORD), word)
    }

    /// The file for what its process prints.
    ///
    /// # Errors
    /// The file system's failure.
    pub(super) fn output(&self) -> io::Result<File> {
        output_in(&self.path)
    }

    /// Where that file is, told from the state directory `state`.
    pub(super) fn output_from(&self, state: &Path) -> String {
        let output = self.path.join(OUTPUT);
        let told = output.strip_prefix(state).unwrap_or(Path::new(OUTPUT));
        told.display().to_string()
    }

    /// Deletes what its process printed, and nothing else.
    ///
    /// # Errors
    /// The file system's failure.
    pub(super) fn remove_output(&self) -> io::Result<()> {
        match fs::remove_file(self.path.join(OUTPUT)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            Ok(()) | Err(_) => Ok(()),
        }
    }

    /// Clears it away.
    pub(super) fn remove(&self) {
        self.keep_output();
        if let Err(error) = fs::remove_dir_all(&self.path)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::debug!(%error, "the directory of a process could not be cleared away");
        }
    }

    /// Clears away all but what its process printed, for whoever is told to look there.
    pub(super) fn keep_output(&self) {
        // What is to be done goes first: a process that finds no word here must not find that either.
        for name in [ORDER, STARTED, WORD, LOCK] {
            if let Err(error) = fs::remove_file(self.path.join(name))
                && error.kind() != io::ErrorKind::NotFound
            {
                tracing::debug!(%error, name, "a file of a process could not be removed");
            }
        }
    }
}

/// An empty file `output` in the private directory `dir`, made when missing.
///
/// # Errors
/// The file system's failure.
pub(super) fn output_in(dir: &Path) -> io::Result<File> {
    private_dir(dir)?;
    private(OpenOptions::new().write(true).create(true).truncate(true)).open(dir.join(OUTPUT))
}

/// Clears away what is left in `dirs` of what ended long before `now`.
pub(super) fn clear_old(dirs: &Path, now: SystemTime) {
    for entry in fs::read_dir(dirs).into_iter().flatten().flatten() {
        let written = entry.metadata().and_then(|entry| entry.modified());
        let is_old = written.is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > KEPT));
        let dir = WorkDir::<(), ()>::at(entry.path());
        if is_old && let Ok(Some(_hold)) = dir.hold() {
            dir.remove();
        }
    }
}

fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    options.mode(0o600)
}

/// Makes the names in a directory survive a power cut.
fn sync(dir: Option<&Path>) -> io::Result<()> {
    dir.map_or(Ok(()), |dir| File::open(dir)?.sync_all())
}

/// The `program` without what it is to do, begun in `from` in a process group of its own, so that it goes on
/// when this process ends. Nothing is asked of it, and what it prints goes to `output`.
///
/// # Errors
/// The file system's failure.
pub(super) fn program_in(program: &Path, from: &Path, output: File) -> io::Result<Command> {
    let mut command = Command::new(program);
    command
        .current_dir(from)
        .stdin(Stdio::null())
        .stderr(output.try_clone()?)
        .stdout(output)
        .process_group(0);
    Ok(command)
}
