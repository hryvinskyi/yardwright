//! What a comparison is made from, as sums: two of them can be held against each other by these
//! when what they were made from is one and the same.

use std::fmt::Write as _;
use std::fs;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use yw_run::Pipeline;

use super::configured::ConfiguredRun;
use super::file::KnownTask;
use super::laid::{Held, NotLaid};

/// The SHA-256 of something, in hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Sum(String);

impl Sum {
    /// The sum of `parts` in their order. Each goes in with its length, so that no others have the
    /// same.
    pub fn of<P: AsRef<[u8]>>(parts: impl IntoIterator<Item = P>) -> Self {
        let mut sum = Sha256::new();
        for part in parts {
            let part = part.as_ref();
            sum.update(part.len().to_string());
            sum.update(b":");
            sum.update(part);
        }
        let digits = sum.finalize().into_iter();
        Self(digits.fold(String::new(), |mut digits, byte| {
            let _ = write!(digits, "{byte:02x}");
            digits
        }))
    }

    /// The digits.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The sum of all that `folder` holds: the names, what the files say and whether they can be
    /// run.
    fn of_folder(folder: &Path) -> Result<Self, NotLaid> {
        let mut held = Held::of(folder)?;
        held.folders.sort();
        held.files.sort();
        let mut parts: Vec<Vec<u8>> = Vec::new();
        for path in &held.folders {
            parts.push(path.as_os_str().as_bytes().to_vec());
        }
        for path in &held.files {
            let at = folder.join(path);
            let read = || Ok((fs::metadata(&at)?.permissions().mode(), fs::read(&at)?));
            let (mode, text) = read().map_err(|error| NotLaid::Unread {
                at: at.clone(),
                error,
            })?;
            let is_run = if mode & 0o111 == 0 { "text" } else { "program" };
            parts.push(path.as_os_str().as_bytes().to_vec());
            parts.push(is_run.into());
            parts.push(text);
        }
        Ok(Self::of(parts))
    }

    /// The same for a folder that may be left out.
    fn of_named(folder: Option<&Path>) -> Result<String, NotLaid> {
        let sum = folder.map(Self::of_folder).transpose()?;
        Ok(sum.map_or_else(String::new, |sum| sum.0))
    }
}

impl KnownTask {
    /// The sum of the task: of what its agents are told, of what they find, and of what judges
    /// their work.
    ///
    /// # Errors
    /// [`NotLaid`] naming the first file that no attempt could get.
    pub fn sum(&self) -> Result<Sum, NotLaid> {
        let text = fs::read_to_string(&self.text).map_err(|error| NotLaid::Unread {
            at: self.text.clone(),
            error,
        })?;
        let accept = &self.accept;
        let solved_by = self.solved_by.as_ref();
        let mut parts = vec![
            self.at.to_string(),
            solved_by.map_or_else(String::new, ToString::to_string),
            self.title.to_string(),
            text,
            Sum::of_named(self.known.as_deref())?,
            Sum::of_named(accept.files.as_deref())?,
            accept.time.as_nanos().to_string(),
        ];
        parts.push(accept.keep.iter().count().to_string());
        parts.extend(accept.keep.iter().map(ToString::to_string));
        for check in &accept.checks {
            parts.extend([check.name.clone(), check.command.clone()]);
        }
        Ok(Sum::of(parts))
    }
}

impl ConfiguredRun {
    /// The sum of the configuration, whose attempts follow `pipeline`.
    ///
    /// # Errors
    /// [`NotLaid`] naming the first of its files that no attempt could get.
    pub fn sum(&self, pipeline: &Pipeline) -> Result<Sum, NotLaid> {
        let steps = format!("{pipeline:?}");
        let files = Sum::of_named(self.files.as_deref())?;
        Ok(Sum::of([self.settings_sum(), &steps, &files]))
    }
}
