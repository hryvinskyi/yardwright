//! Connections to the database, and the file it stands in.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use rusqlite::config::DbConfig;
use rusqlite::{Connection, OpenFlags};

use crate::error::StoreError;
use crate::layout;

/// Whose graphs a store keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Those of the checkouts of one person. A command waits for another one that is building.
    Machine,
    /// Those that a team publishes. A request is refused rather than kept waiting, and what was
    /// answered as written survives a loss of power.
    Team,
}

impl Purpose {
    const fn patience(self) -> Duration {
        match self {
            Self::Machine => Duration::from_secs(30),
            Self::Team => Duration::from_secs(5),
        }
    }

    const fn settings(self) -> &'static str {
        match self {
            Self::Machine => "PRAGMA synchronous = NORMAL; PRAGMA cache_size = -16384;",
            Self::Team => "PRAGMA synchronous = FULL; PRAGMA cache_size = -65536;",
        }
    }
}

/// What holds on every connection. Sorting never writes to a temporary file, so that a store in memory
/// leaves nothing on the disk.
const SETTINGS: &str =
    "PRAGMA foreign_keys = ON; PRAGMA trusted_schema = OFF; PRAGMA temp_store = MEMORY;";

/// How many statements a connection keeps prepared.
const STATEMENTS: usize = 128;

/// Where the database is, and how it is used.
#[derive(Debug)]
pub(crate) struct Place {
    address: PathBuf,
    /// Says that the address is a URI. The path of a file is never read as one.
    kind: OpenFlags,
    purpose: Purpose,
    /// One connection that is open as long as the store. Without it a database in memory would end
    /// between two calls, and SQLite would write the log of a file back at the end of each.
    _anchor: Mutex<Connection>,
}

impl Place {
    /// A file that only its owner can read, in a directory that only its owner can enter. A directory
    /// that is there already stays as it is.
    pub(crate) fn file(path: &Path, purpose: Purpose) -> Result<Self, StoreError> {
        if path.is_symlink() {
            return Err(StoreError::Link);
        }
        if let Some(directory) = path.parent().filter(|above| !above.as_os_str().is_empty()) {
            create_directory(directory)?;
        }
        create_file(path)?;
        Self::at(path.to_owned(), OpenFlags::empty(), purpose)
    }

    /// A new database in memory, apart from every other one.
    pub(crate) fn memory(purpose: Purpose) -> Result<Self, StoreError> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let address = format!("file:/code-graph-{number}?vfs=memdb");
        Self::at(address.into(), OpenFlags::SQLITE_OPEN_URI, purpose)
    }

    fn at(address: PathBuf, kind: OpenFlags, purpose: Purpose) -> Result<Self, StoreError> {
        let mut anchor = connect_to(&address, kind, purpose)?;
        layout::bring_up_to_date(&mut anchor, purpose.patience())?;
        Ok(Self {
            address,
            kind,
            purpose,
            _anchor: Mutex::new(anchor),
        })
    }

    /// Another connection to it.
    pub(crate) fn connect(&self) -> Result<Connection, StoreError> {
        connect_to(&self.address, self.kind, self.purpose)
    }
}

fn connect_to(address: &Path, kind: OpenFlags, purpose: Purpose) -> Result<Connection, StoreError> {
    // Without the flag to create it, a file that was deleted meanwhile is not made anew.
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX | kind;
    let db = Connection::open_with_flags(address, flags)?;
    db.busy_timeout(purpose.patience())?;
    // Otherwise SQLite plans a kept statement anew for each value that is bound to it.
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG, true)?;
    db.execute_batch(SETTINGS)?;
    db.execute_batch(purpose.settings())?;
    db.set_prepared_statement_cache_capacity(STATEMENTS);
    Ok(db)
}

#[cfg(unix)]
fn create_directory(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
}

#[cfg(not(unix))]
fn create_directory(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

/// The files that SQLite puts beside it get the mode of this one.
#[cfg(unix)]
fn create_file(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn create_file(path: &Path) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map(drop)
}
