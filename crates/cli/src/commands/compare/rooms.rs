//! Where the repositories stand in which the work of a comparison is done and judged.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use yw_run::RunKey;
use yw_run_local::Room;

use crate::commands::kept::{clear, private_dir};
use crate::commands::trees_root::runs_root;
use crate::failure::Failure;

/// The folder for the repositories of the work that is under way. None of them outlives the attempt
/// that it is for: the next one could read there how the task was done.
pub(super) struct Rooms {
    dir: PathBuf,
    /// What the checkout is called whose tasks are done.
    checkout: OsString,
}

/// The folder for one part of the work: an attempt, or the look at the tasks.
pub(super) struct PartRoom {
    dir: PathBuf,
    checkout: OsString,
}

impl Rooms {
    /// Those for what is known as `name`, beside the trees of the runs of `checkout`.
    pub(super) fn of(checkout: &Path, name: &str) -> Self {
        Self {
            dir: runs_root(checkout).join(format!("compare-{name}")),
            checkout: checkout.file_name().unwrap_or("work".as_ref()).to_owned(),
        }
    }

    /// The folder itself.
    pub(super) fn dir(&self) -> &Path {
        &self.dir
    }

    /// The one for the part called `name`, with whatever stands there.
    pub(super) fn room(&self, name: &str) -> PartRoom {
        PartRoom {
            dir: self.dir.join(name),
            checkout: self.checkout.clone(),
        }
    }

    /// The same with nothing in it.
    ///
    /// # Errors
    /// A [`Failure`] when something stays, or nothing can be made there.
    pub(super) fn emptied(&self, name: &str) -> Result<PartRoom, Failure> {
        let room = self.room(name);
        let made = clear(&room.dir).and_then(|()| private_dir(&room.work()));
        made.map_err(|error| no_room(&room.dir, &error))?;
        Ok(room)
    }

    /// Deletes all of them, and the folder of the trees when nothing else is in it.
    ///
    /// # Errors
    /// A [`Failure`] when something of them stays.
    pub(super) fn clear(&self) -> Result<(), Failure> {
        clear(&self.dir).map_err(|error| no_room(&self.dir, &error))?;
        if let Some(trees) = self.dir.parent() {
            // The trees of runs lie there too.
            let _ = fs::remove_dir(trees);
        }
        Ok(())
    }
}

impl PartRoom {
    fn work(&self) -> PathBuf {
        self.dir.join("work")
    }

    /// The repository that the work begins in. It is called what the checkout is, and that can be
    /// anything: so it stands apart from those that the judge names.
    pub(super) fn repository(&self) -> PathBuf {
        self.work().join(&self.checkout)
    }

    /// The tree of the attempt that is known by `key`.
    pub(super) fn tree(&self, key: &RunKey) -> PathBuf {
        runs_root(&self.repository()).join(key.as_str())
    }

    /// Where the judge works, whose commands print into `records`.
    pub(super) fn for_the_judge<'a>(&'a self, records: &'a Path) -> Room<'a> {
        Room {
            trees: &self.dir,
            records,
        }
    }
}

fn no_room(room: &Path, error: &io::Error) -> Failure {
    let message = format!("{} cannot be emptied: {error}.", room.display());
    Failure::config("comparison_impossible", message)
}

#[cfg(test)]
#[path = "rooms_tests.rs"]
mod tests;
