//! A folder that is there for one use only.

use std::fs::{self, DirBuilder};
use std::io;
use std::mem;
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};

/// An empty folder that only its owner can open. It goes with what was put in it.
pub(crate) struct EmptyPlace(PathBuf);

impl EmptyPlace {
    /// Makes one in the folder `parent`, with a name that begins with `kind`. What an earlier use left
    /// that could not be removed is passed over.
    pub(crate) fn make(parent: &Path, kind: &str) -> io::Result<Self> {
        // Whoever is told the path works elsewhere, so it is a whole one.
        let parent = fs::canonicalize(parent)?;
        let mut number = 1_u32;
        loop {
            let place = parent.join(format!("{kind}-{number}"));
            match DirBuilder::new().mode(0o700).create(&place) {
                Ok(()) => return Ok(Self(place)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
                Err(error) => return Err(error),
            }
        }
    }

    /// Leaves it, with what was put in it.
    pub(crate) fn keep(self) {
        mem::forget(self);
    }

    /// Where it is.
    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for EmptyPlace {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            tracing::debug!(%error, "a folder for one use could not be removed");
        }
    }
}
