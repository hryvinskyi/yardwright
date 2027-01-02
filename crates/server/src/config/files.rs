//! Where the files stand that the server keeps beside its database.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::ConfigError;
use crate::hold::DatabaseHold;

/// The word that turns a file off.
const OFF: &str = "off";

/// A file beside the database that the server can do without.
struct Kept {
    /// The variable that names it.
    var: &'static str,
    /// What follows the name of the database when nobody names the file.
    suffix: &'static str,
}

const CODE: Kept = Kept {
    var: "YW_CODE_DATABASE",
    suffix: ".code",
};

const KNOWLEDGE: Kept = Kept {
    var: "YW_KNOWLEDGE_DATABASE",
    suffix: ".knowledge",
};

/// The files beside the database; `None` for one that is turned off.
pub(super) struct Files {
    /// The graphs of code that the team shares.
    pub code: Option<PathBuf>,
    /// The index by which notes are found.
    pub knowledge: Option<PathBuf>,
}

/// The files beside the database: each as it is named, or the database's name with a word after it.
///
/// # Errors
/// [`ConfigError::Invalid`] when something else of the server stands at one of the paths.
pub(super) fn parse_files(
    get: &impl Fn(&str) -> Option<String>,
    database: &Path,
    snapshots: Option<&Path>,
) -> Result<Files, ConfigError> {
    let mut taken = Taken::default();
    taken.hold(database, "the database named by YW_DATABASE");
    if let Some(snapshots) = snapshots {
        let what = "the directory named by YW_SNAPSHOT_DIR".to_owned();
        taken.0.push((snapshots.to_owned(), what));
    }
    Ok(Files {
        code: taken.find_place(get, database, &CODE)?,
        knowledge: taken.find_place(get, database, &KNOWLEDGE)?,
    })
}

/// The paths at which something stands, each with what it is.
#[derive(Default)]
struct Taken(Vec<(PathBuf, String)>);

impl Taken {
    /// Takes the path of a database, and those of the files beside it.
    fn hold(&mut self, file: &Path, what: &str) {
        let beside = files_beside(file).into_iter();
        let beside = beside.map(|path| (path, format!("a file that is kept beside {what}")));
        self.0.push((file.to_owned(), what.to_owned()));
        self.0.extend(beside);
    }

    fn find_place(
        &mut self,
        get: &impl Fn(&str) -> Option<String>,
        database: &Path,
        kept: &Kept,
    ) -> Result<Option<PathBuf>, ConfigError> {
        let file = match get(kept.var) {
            Some(text) if text.trim().eq_ignore_ascii_case(OFF) => return Ok(None),
            Some(text) => PathBuf::from(text.trim()),
            None => with(database, kept.suffix),
        };
        let beside = files_beside(&file);
        let mut taken = self.0.iter();
        if let Some((_, what)) = taken.find(|(path, _)| *path == file || beside.contains(path)) {
            return Err(ConfigError::Invalid {
                var: kept.var,
                reason: format!(
                    "{} or a file that is kept beside it is {what}; name a file of its own, or 'off'",
                    file.display()
                ),
            });
        }
        self.hold(&file, &format!("the file named by {}", kept.var));
        Ok(Some(file))
    }
}

/// The lock file of a database, and what SQLite keeps beside it while it works.
fn files_beside(file: &Path) -> [PathBuf; 4] {
    let of_sqlite = |suffix| with(file, suffix);
    [
        DatabaseHold::lock_path(file),
        of_sqlite("-wal"),
        of_sqlite("-shm"),
        of_sqlite("-journal"),
    ]
}

fn with(path: &Path, suffix: &str) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}
