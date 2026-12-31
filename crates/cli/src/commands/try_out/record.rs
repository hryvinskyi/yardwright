//! What this machine remembers of its tries: one file for each, written before the thing it tells of is
//! made, so that whatever a try left behind can be found and removed.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use yw_client::credentials::CredentialKey;
use yw_client::paths::same_dir;
use yw_client::state::{read_json, write_json_durably};
use yw_domain::handle::Handle;

use super::engine::{Tag, Used};

/// One try.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The random id its container and volume carry in their label.
    pub id: String,
    /// The name of both.
    pub name: String,
    /// The top of the work tree it was made in.
    pub root: PathBuf,
    /// The container program it was made with.
    pub used: Used,
    /// The server's image.
    pub image: String,
    /// The port of this computer the server is reached at.
    pub port: u16,
    /// The server and the project, by which the sign-in is stored.
    pub key: CredentialKey,
    /// The project's admin.
    pub admin: Handle,
    /// The settings file as yw wrote it.
    pub settings: String,
    /// Whether the line by which git does not list that file is yw's.
    pub is_hidden_here: bool,
    /// Whether everything was made.
    pub is_whole: bool,
}

impl Record {
    /// What its container and its volume are found by.
    pub fn tag(&self) -> Tag<'_> {
        Tag {
            id: &self.id,
            name: &self.name,
        }
    }
}

/// The records of this machine.
pub struct Records {
    dir: PathBuf,
}

impl Records {
    /// Those kept under the state directory `base`.
    pub fn new(base: &Path) -> Self {
        Self {
            dir: base.join("tries"),
        }
    }

    /// The record of the try made in the work tree at `root`.
    pub fn made_in(&self, root: &Path) -> Option<Record> {
        self.find(|record| record.root == root || same_dir(&record.root, root))
    }

    /// The record of the try whose server is that of `key`.
    pub fn of_server(&self, key: &CredentialKey) -> Option<Record> {
        self.find(|record| record.key == *key)
    }

    fn find(&self, is_it: impl Fn(&Record) -> bool) -> Option<Record> {
        let entries = fs::read_dir(&self.dir).ok()?;
        entries
            .filter_map(|entry| read_json::<Record>(&entry.ok()?.path()))
            .find(is_it)
    }

    /// Keeps `record` in place of what was known of the same try.
    ///
    /// # Errors
    /// The file system's failure.
    pub fn keep(&self, record: &Record) -> io::Result<()> {
        write_json_durably(&self.file(record), record)
    }

    /// Forgets the try.
    ///
    /// # Errors
    /// The file system's failure.
    pub fn forget(&self, record: &Record) -> io::Result<()> {
        fs::remove_file(self.file(record))
    }

    fn file(&self, record: &Record) -> PathBuf {
        self.dir.join(format!("{}.json", record.id))
    }
}
