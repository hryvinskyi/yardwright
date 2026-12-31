//! What Git says of a checkout. No link is followed and nothing is written. No filter of the checkout is
//! run either, but for one question: whether the working tree is what a commit has. To answer that, Git
//! runs the clean filters that the person configured on each file whose time changed.

mod disk;
mod history;
mod listing;
mod objects;
mod remotes;

use std::path::{Path, PathBuf};
use std::process::Command;

use yw_code_model::names::RelativePath;
use yw_code_model::snapshot::Revision;

pub(crate) use disk::{Disk, OnDisk};
pub use history::{Distance, History, Order};
pub(crate) use listing::{Stands, files, is_listed, list};
pub(crate) use objects::Objects;

use crate::error::{Error, Result};
use crate::view::Fixed;
use listing::closed_directories;

/// A checkout.
#[derive(Debug, Clone)]
pub(crate) struct Repo {
    /// The root of the working tree.
    pub(crate) root: PathBuf,
    /// Git's own directory for this working tree.
    pub(crate) directory: PathBuf,
}

/// Git in a directory, as itself: what the environment and the checkout would change in it is off.
fn command(directory: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(directory)
        .args([
            "--no-replace-objects",
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
        ])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
    command
}

/// How many bytes are read of something at most.
fn limit(most: usize) -> u64 {
    u64::try_from(most).unwrap_or(u64::MAX)
}

fn output(directory: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let done = command(directory).args(args).output()?;
    if !done.status.success() {
        return Err(Error::Git);
    }
    Ok(done.stdout)
}

/// The same, with what Git warned of. It does so in the language of the person when nobody says otherwise.
fn output_and_warnings(directory: &Path, args: &[&str]) -> Result<(Vec<u8>, String)> {
    let done = command(directory).env("LC_ALL", "C").args(args).output()?;
    if !done.status.success() {
        return Err(Error::Git);
    }
    let warnings = String::from_utf8_lossy(&done.stderr).into_owned();
    Ok((done.stdout, warnings))
}

fn text(directory: &Path, args: &[&str]) -> Result<String> {
    String::from_utf8(output(directory, args)?).map_err(|_| Error::Git)
}

impl Repo {
    /// The checkout that holds a directory.
    pub(crate) fn discover(directory: &Path) -> Result<Self> {
        let told = text(
            directory,
            &["rev-parse", "--show-toplevel", "--absolute-git-dir"],
        )?;
        let mut lines = told.lines();
        let (Some(root), Some(own), None) = (lines.next(), lines.next(), lines.next()) else {
            return Err(Error::Git);
        };
        Ok(Self {
            root: Path::new(root).canonicalize()?,
            directory: Path::new(own).canonicalize()?,
        })
    }

    /// The commit that a name stands for.
    pub(crate) fn revision(&self, name: &str) -> Result<Revision> {
        let commit = format!("{name}^{{commit}}");
        let told = text(
            &self.root,
            &["rev-parse", "--verify", "--end-of-options", &commit],
        )
        .map_err(|_| Error::Revision)?;
        Revision::parse(told.trim_end()).map_err(|_| Error::Revision)
    }

    /// The commit that the working tree lies on. Where there is none yet it is the name that Git gives
    /// to no commit.
    pub(crate) fn head(&self) -> Result<Revision> {
        match self.revision("HEAD") {
            Err(Error::Revision) => Revision::parse(&"0".repeat(40)).map_err(|_| Error::Revision),
            told => told,
        }
    }

    /// Whether the working tree and the staging area are what the commit has: nothing is changed, and
    /// nothing is new that Git does not ignore. A file that Git was told not to look at may be changed
    /// without a word, so that a tree with one is not taken for the commit. Neither is a tree with a
    /// directory that Git could not open.
    ///
    /// Git runs the configured clean filters here, as every `git status` does.
    pub(crate) fn is_clean(&self) -> Result<bool> {
        let (changed, warnings) = output_and_warnings(
            &self.root,
            &[
                "status",
                "--porcelain=v1",
                "--untracked-files=all",
                "--ignore-submodules=none",
            ],
        )?;
        if !changed.is_empty() || closed_directories(&warnings).next().is_some() {
            return Ok(false);
        }
        let listed = output(&self.root, &["ls-files", "-v", "-z"])?;
        let mut rows = listed
            .split(|byte| *byte == 0)
            .filter(|row| !row.is_empty());
        Ok(rows.all(|row| row.starts_with(b"H ")))
    }

    /// The files that are the same under another path since a commit, though their texts may differ:
    /// the path before and the path after.
    ///
    /// For the working tree the staging area is asked. Git compares files on the disk through the
    /// filters of the checkout, and a file that nobody staged is of no comparison at all.
    pub(crate) fn renamed(
        &self,
        before: &Revision,
        after: &Fixed,
    ) -> Result<Vec<(RelativePath, RelativePath)>> {
        const FORM: [&str; 4] = ["-z", "-M", "--name-status", "--diff-filter=R"];
        let mut args = match after {
            Fixed::Working | Fixed::Staged => vec!["diff-index", "--cached"],
            Fixed::Revision(_) => vec!["diff-tree", "-r"],
        };
        args.extend(FORM);
        args.push(before.as_str());
        if let Fixed::Revision(after) = after {
            args.push(after.as_str());
        }
        args.push("--");
        let told = output(&self.root, &args)?;
        // Each pair is told as `R100`, the path before and the path after.
        let parts: Vec<_> = told.split(|byte| *byte == 0).collect();
        let path = |bytes: &[u8]| RelativePath::parse(std::str::from_utf8(bytes).ok()?).ok();
        Ok(parts
            .as_chunks::<3>()
            .0
            .iter()
            .filter_map(|[_, before, after]| Some((path(before)?, path(after)?)))
            .collect())
    }
}
