//! Where the graphs of code that the team shares are kept.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::ConfigError;
use crate::hold::DatabaseHold;

/// The variable that names the file.
const VAR: &str = "YW_CODE_DATABASE";

/// The word that turns the graphs off.
const OFF: &str = "off";

/// What the configuration says of the other files of the server.
pub(super) struct Taken<'a> {
    /// The database.
    pub database: &'a Path,
    /// The directory of its snapshots, when they are taken.
    pub snapshots: Option<&'a Path>,
}

/// The file of the graphs: the one that is named, or the database's name with `.code` after it. `None`
/// when they are turned off.
///
/// # Errors
/// [`ConfigError::Invalid`] when something else of the server stands at the path.
pub(super) fn parse_code_database(
    get: &impl Fn(&str) -> Option<String>,
    taken: &Taken<'_>,
) -> Result<Option<PathBuf>, ConfigError> {
    let file = match get(VAR) {
        Some(text) if text.trim().eq_ignore_ascii_case(OFF) => return Ok(None),
        Some(text) => PathBuf::from(text.trim()),
        None => with(taken.database, ".code"),
    };
    let what = if file == taken.database {
        "the database named by YW_DATABASE"
    } else if file == DatabaseHold::lock_path(taken.database) {
        "the lock file of the database"
    } else if taken.snapshots == Some(&*file) {
        "the directory named by YW_SNAPSHOT_DIR"
    } else {
        return Ok(Some(file));
    };
    Err(ConfigError::Invalid {
        var: VAR,
        reason: format!("it names {what}; name a file of its own, or 'off'"),
    })
}

fn with(path: &Path, suffix: &str) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}
