//! The notes of the places that a run was lent, beside its records. A note is there before its place is, and
//! until nothing is left of the place: so whatever breaks off in between, somebody can still give it up.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::process;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use time::OffsetDateTime;
use yw_extension::{ExtensionId, Offers, Settings};
use yw_run::ExecutorName;

use crate::private_files::{PrivateFiles, UNFINISHED};
use crate::settings::{CheckCommand, ExecutorSettings};

/// Where the notes are in the folder of a run's records.
const FOLDER: &str = "lent";

/// Held beside the folder while a note is written or deleted: another process of yw may prepare a tree of
/// the same run.
const LOCK: &str = "lent.lock";

/// How many digits tell one place from every other.
const DIGITS: usize = 16;

/// A place that the run was lent, or has asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LentPlace {
    /// What the program that lends it knows it by. No other place ever has this name.
    pub name: String,
    /// What the settings call it.
    pub executor: ExecutorName,
    /// The program that lends it.
    pub extension: ExtensionId,
    /// What that program was set to when it was asked. It is asked for this place by no others.
    #[serde(default, skip_serializing_if = "Settings::is_empty")]
    pub settings: Settings,
    /// The tree whose work it is for.
    pub tree: PathBuf,
    /// When it was asked for first.
    #[serde(with = "time::serde::rfc3339")]
    pub since: OffsetDateTime,
    /// What the program itself calls it; none until it was ready.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    /// What it has, as far as it is known.
    #[serde(default)]
    pub offers: Offers,
    /// Until when it stands without being asked for again; none when that has no end.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub until: Option<OffsetDateTime>,
    /// The commands that prepared it as it stands.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) prepared_by: Vec<CheckCommand>,
}

impl LentPlace {
    /// One that is about to be asked for by the `executor`, for work in the `tree` of `owner`.
    pub(super) fn new(executor: &ExecutorSettings, tree: &Path, owner: &str) -> Self {
        let since = OffsetDateTime::now_utc();
        let mut digest = Sha256::new();
        for part in [
            owner.as_bytes(),
            tree.as_os_str().as_encoded_bytes(),
            &since.unix_timestamp_nanos().to_le_bytes(),
            &process::id().to_le_bytes(),
        ] {
            digest.update(part);
            digest.update([0]);
        }
        let digits: String = digest
            .finalize()
            .iter()
            .flat_map(|byte| [byte >> 4, byte & 15])
            .take(DIGITS)
            .filter_map(|digit| char::from_digit(digit.into(), 16))
            .collect();
        Self {
            name: format!("yw-{}-{digits}", executor.name),
            executor: executor.name.clone(),
            extension: executor.extension.clone(),
            settings: executor.settings.clone(),
            tree: tree.to_owned(),
            since,
            handle: None,
            offers: Offers::default(),
            until: None,
            prepared_by: Vec::new(),
        }
    }
}

/// The notes of one run.
#[derive(Debug, Clone)]
pub struct LentPlaces {
    files: PrivateFiles,
}

impl LentPlaces {
    /// The notes kept beside `records`, the folder of a run's records.
    pub fn beside(records: &Path) -> Self {
        Self {
            files: PrivateFiles::at(records.with_file_name(FOLDER)),
        }
    }

    /// All places that the run was lent and has not given up, the oldest first.
    ///
    /// # Errors
    /// The notes cannot be read. There may be places.
    pub fn all(&self) -> io::Result<Vec<LentPlace>> {
        let listed = match fs::read_dir(self.files.configured()) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            listed => listed?,
        };
        let mut all: Vec<LentPlace> = Vec::new();
        for file in listed {
            let file = file?;
            if file.file_name() == UNFINISHED {
                continue;
            }
            match fs::read(file.path()) {
                // It was given up meanwhile.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                note => all.push(serde_json::from_slice(&note?)?),
            }
        }
        all.sort_by(|one, other| (one.since, &one.name).cmp(&(other.since, &other.name)));
        Ok(all)
    }

    /// The place of the `executor`, as it is set now, for work in the `tree`.
    pub(super) fn of(
        &self,
        executor: &ExecutorSettings,
        tree: &Path,
    ) -> io::Result<Option<LentPlace>> {
        let mut all = self.all()?.into_iter();
        Ok(all.find(|place| {
            place.executor == executor.name
                && place.extension == executor.extension
                && place.settings == executor.settings
                && place.tree == tree
        }))
    }

    pub(super) fn write(&self, place: &LentPlace) -> io::Result<()> {
        let note = serde_json::to_vec_pretty(place)?;
        let _alone = self.alone()?;
        self.files.put(&format!("{}.json", place.name), &note)
    }

    pub(super) fn forget(&self, place: &LentPlace) -> io::Result<()> {
        let _alone = self.alone()?;
        self.files.take_out(format!("{}.json", place.name))
    }

    /// Has nobody else change the notes for as long as the answer is there.
    fn alone(&self) -> io::Result<File> {
        let lock = self.files.configured().with_file_name(LOCK);
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(lock)?;
        lock.lock()?;
        Ok(lock)
    }
}
