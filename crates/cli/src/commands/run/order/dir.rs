//! Where an order is kept, and what is done to its files.

use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use yw_client::state::{read_json, write_json_durably};
use yw_domain::ids::RunOrderId;

use super::super::lock::release;
use super::{Kept, Word};

const ORDER: &str = "order.json";
const STARTED: &str = "started";
const LOCK: &str = "lock";
pub(super) const WORD: &str = "word.json";
pub(in super::super) const OUTPUT: &str = "output";

/// How long what is left of an order is kept.
const KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The directory of one order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in super::super) struct OrderDir {
    path: PathBuf,
}

/// The hold on an order: whoever has it is the one that carries it out or answers for it.
#[derive(Debug)]
pub(in super::super) struct Hold(File);

impl Drop for Hold {
    fn drop(&mut self) {
        release(&self.0);
    }
}

impl OrderDir {
    /// The directory of an order at `path`, whether it exists or not.
    pub(super) const fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// The directory of the order `id` among those in `orders`, whether it exists or not.
    pub(in super::super) fn of(orders: &Path, id: RunOrderId) -> Self {
        Self::at(orders.join(id.to_string()))
    }

    /// Every order that is written down in `orders`.
    pub(in super::super) fn all(orders: &Path) -> Vec<(RunOrderId, Self)> {
        fs::read_dir(orders)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .map(|id| (RunOrderId(id), Self::of(orders, RunOrderId(id))))
            .collect()
    }

    /// Where it is.
    pub(in super::super) fn path(&self) -> &Path {
        &self.path
    }

    /// Writes the order down before anything is asked of the server for it.
    ///
    /// # Errors
    /// The file system's failure.
    pub(in super::super) fn write(&self, kept: &Kept) -> io::Result<()> {
        private_dir(&self.path)?;
        write_json_durably(&self.path.join(ORDER), kept)?;
        sync(self.path.parent())
    }

    /// The order; none when it is not written down here, or no longer.
    pub(in super::super) fn kept(&self) -> Option<Kept> {
        read_json(&self.path.join(ORDER))
    }

    /// Marks that its process is begun, for good, before it is.
    ///
    /// # Errors
    /// [`io::ErrorKind::AlreadyExists`] when one was begun already; the file system's failure.
    pub(in super::super) fn start(&self) -> io::Result<()> {
        private(OpenOptions::new().write(true).create_new(true))
            .open(self.path.join(STARTED))?
            .sync_all()?;
        sync(Some(&self.path))
    }

    /// Whether a process was begun for it.
    pub(in super::super) fn is_started(&self) -> bool {
        self.path.join(STARTED).exists()
    }

    /// When a process was begun for it; none when none was.
    pub(in super::super) fn started_at(&self) -> Option<SystemTime> {
        let started = fs::metadata(self.path.join(STARTED)).ok()?;
        started.modified().ok()
    }

    /// The hold on it; none while a process has it.
    ///
    /// # Errors
    /// The file system's failure, also when the order is not here any more.
    pub(in super::super) fn hold(&self) -> io::Result<Option<Hold>> {
        let file = private(OpenOptions::new().write(true).create(true).truncate(false))
            .open(self.path.join(LOCK))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Hold(file))),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    /// How it went; none until that is said.
    pub(in super::super) fn word(&self) -> Option<Word> {
        read_json(&self.path.join(WORD))
    }

    /// Says how it went.
    ///
    /// # Errors
    /// The file system's failure.
    pub(in super::super) fn say(&self, word: &Word) -> io::Result<()> {
        write_json_durably(&self.path.join(WORD), word)
    }

    /// The file for what its process prints.
    ///
    /// # Errors
    /// The file system's failure.
    pub(in super::super) fn output(&self) -> io::Result<File> {
        output_in(&self.path)
    }

    /// Where that file is, told from the state directory `state`.
    pub(in super::super) fn output_from(&self, state: &Path) -> String {
        let output = self.path.join(OUTPUT);
        let told = output.strip_prefix(state).unwrap_or(Path::new(OUTPUT));
        told.display().to_string()
    }

    /// Clears it away.
    pub(in super::super) fn remove(&self) {
        self.keep_output();
        if let Err(error) = fs::remove_dir_all(&self.path)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::debug!(%error, "an order could not be cleared away");
        }
    }

    /// Clears away the order and keeps what its process printed, for whoever is told to look there.
    pub(in super::super) fn keep_output(&self) {
        // The order goes first: a process that finds no word here must find no order either.
        for name in [ORDER, STARTED, WORD, LOCK] {
            if let Err(error) = fs::remove_file(self.path.join(name))
                && error.kind() != io::ErrorKind::NotFound
            {
                tracing::debug!(%error, name, "a file of an order could not be removed");
            }
        }
    }
}

/// An empty file `output` in the private directory `dir`, made when missing.
///
/// # Errors
/// The file system's failure.
pub(in super::super) fn output_in(dir: &Path) -> io::Result<File> {
    private_dir(dir)?;
    private(OpenOptions::new().write(true).create(true).truncate(true)).open(dir.join(OUTPUT))
}

/// Clears away what is left in `orders` of what ended long before `now`.
pub(in super::super) fn clear_old(orders: &Path, now: SystemTime) {
    for entry in fs::read_dir(orders).into_iter().flatten().flatten() {
        let written = entry.metadata().and_then(|entry| entry.modified());
        let is_old = written.is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > KEPT));
        let dir = OrderDir::at(entry.path());
        if is_old && let Ok(Some(_hold)) = dir.hold() {
            dir.remove();
        }
    }
}

fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    options.mode(0o600)
}

/// Makes the directory `path`, and those above it that are missing, for its owner alone.
///
/// # Errors
/// The file system's failure.
pub(in super::super) fn private_dir(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

/// Makes the names in a directory survive a power cut.
fn sync(dir: Option<&Path>) -> io::Result<()> {
    dir.map_or(Ok(()), |dir| File::open(dir)?.sync_all())
}
