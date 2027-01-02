//! The file of the index, and the connections to it.

use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

use crate::error::IndexError;

/// The layout of the tables. A file with another one is replaced, but for the one before.
const LAYOUT: u32 = 2;

/// The layout without [`FINDINGS`].
const BEFORE_FINDINGS: u32 = 1;

/// What says that a file is an index of this crate: "ywnx".
const MARK: u32 = 0x7977_6e78;

const TABLES: &str = include_str!("tables.sql");

const FINDINGS: &str = include_str!("findings.sql");

/// How long a connection waits for a writer.
const PATIENCE: Duration = Duration::from_secs(5);

/// What is deleted is overwritten. The last writes may be lost with the power: the next comparison with the
/// documents makes them again.
const SETTINGS: &str =
    "PRAGMA foreign_keys = ON; PRAGMA trusted_schema = OFF; PRAGMA temp_store = MEMORY;
    PRAGMA secure_delete = ON; PRAGMA synchronous = NORMAL; PRAGMA cache_size = -65536;";

/// Makes the file ready, and says whether an index that stood there was thrown away. What does not bear the mark
/// of an index is never touched: the path may be the wrong one.
pub(crate) fn prepare(path: &Path) -> Result<bool, IndexError> {
    if path.is_symlink() {
        return Err(IndexError::Link);
    }
    if let Some(directory) = path.parent().filter(|above| !above.as_os_str().is_empty()) {
        fs::create_dir_all(directory)?;
    }
    create(path)?;
    if fs::metadata(path)?.len() == 0 {
        lay_out(path)?;
        return Ok(false);
    }
    if mark(path)? != Some(MARK) {
        return Err(IndexError::Foreign);
    }
    match is_sound(path) {
        Ok(true) => Ok(false),
        Ok(false) | Err(IndexError::Damaged(_)) => {
            for file in [path.to_owned(), beside(path, "-wal"), beside(path, "-shm")] {
                match fs::remove_file(file) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => {
                        return Err(error.into());
                    }
                    Ok(()) | Err(_) => {}
                }
            }
            create(path)?;
            lay_out(path)?;
            Ok(true)
        }
        Err(error) => Err(error),
    }
}

/// The number that SQLite keeps for the program a database belongs to, read without opening the database. None
/// when the file is no database of SQLite.
fn mark(path: &Path) -> Result<Option<u32>, IndexError> {
    const MAGIC: &[u8] = b"SQLite format 3\0";
    const PLACE: usize = 68;
    let mut head = Vec::new();
    fs::File::open(path)?.take(100).read_to_end(&mut head)?;
    let bytes = head.get(PLACE..).and_then(|rest| rest.first_chunk::<4>());
    Ok(bytes
        .filter(|_| head.starts_with(MAGIC))
        .map(|bytes| u32::from_be_bytes(*bytes)))
}

pub(crate) fn connect(path: &Path) -> Result<Connection, IndexError> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(PATIENCE)?;
    db.execute_batch(SETTINGS)?;
    Ok(db)
}

/// Makes the tables in an empty file. The mark is in the file, and not only in the log, before any table is.
fn lay_out(path: &Path) -> Result<(), IndexError> {
    let mut db = connect(path)?;
    db.pragma_update(None, "application_id", MARK)?;
    db.pragma_update_and_check(None, "journal_mode", "wal", |_| Ok(()))?;
    let writing = db.transaction()?;
    writing.execute_batch(TABLES)?;
    writing.execute_batch(FINDINGS)?;
    writing.pragma_update(None, "user_version", LAYOUT)?;
    Ok(writing.commit()?)
}

/// Whether the tables are whole and of this layout. Those of the one before get what they lack: the vectors in them
/// take hours to be made again.
fn is_sound(path: &Path) -> Result<bool, IndexError> {
    let mut db = connect(path)?;
    let found: u32 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let sound: String = db.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    if sound != "ok" {
        return Ok(false);
    }
    if found == BEFORE_FINDINGS {
        let writing = db.transaction()?;
        writing.execute_batch(FINDINGS)?;
        writing.pragma_update(None, "user_version", LAYOUT)?;
        writing.commit()?;
        return Ok(true);
    }
    Ok(found == LAYOUT)
}

/// The file that SQLite puts beside the one at `path`.
fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    name.into()
}

/// A file that only its owner can read; those that SQLite puts beside it get the same mode.
fn create(path: &Path) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map(drop)
}
