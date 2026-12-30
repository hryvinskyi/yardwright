//! Files that git does not keep, copied from the checkout into a tree that is made ready.
//!
//! An agent wrote the branch of the tree, and anything can stand in the checkout. So no link is
//! followed in either, and what git would take into a commit is not copied.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, Metadata};
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use thiserror::Error;

use yw_domain::run::copied::{CopiedPath, CopiedPaths, is_gits_own};
use yw_domain::run::story::plain_line;

use super::cleared::is_absence;
use super::found_before::Note;
use super::git::git;
use super::known_to_git::Asking;
use super::placed::{Placing, UNFINISHED};
use super::{TreeError, Trees};

const MIB: u64 = 1024 * 1024;

/// The most a tree gets.
const LIMITS: Limits = Limits {
    files: 1000,
    bytes: 64 * MIB,
};

/// How many files an error names.
const MOST_NAMED: usize = 5;

/// What becomes of the other files when one is found that cannot be copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfit {
    /// The tree gets none of them when it is found before the first one is copied. When only its own
    /// copying fails, the tree has the others all the same.
    StopsAll,
    /// The tree gets them.
    IsLeftOut,
}

/// Why a tree did not get every file.
#[derive(Debug, Error)]
pub enum CopyError {
    /// These are not in the tree as they are in the checkout.
    #[error("files of run.copy cannot be put into the tree: {}", listed(.0))]
    Refused(Vec<NotCopied>),
    /// There are more files than a tree gets, so it got none.
    #[error("run.copy leads to more than {0} files, so none is put into the tree")]
    Many(usize),
    /// They hold more than a tree gets, so it got none.
    #[error("the files of run.copy hold more than {}, so none is put into the tree", size(*.0))]
    Large(u64),
    /// Git gave no answer, so the tree got none.
    #[error(
        "git could not say whether it ignores the files of run.copy, so none is put into the tree"
    )]
    Unanswered,
    /// What was in the tree before could not be written down, so the tree got none.
    #[error(
        "it could not be noted what the tree held before the files of run.copy, so none is put into \
         it: {0}"
    )]
    Unnoted(#[source] io::Error),
    /// The time was up.
    #[error("the time was up before the files of run.copy were in the tree")]
    OutOfTime,
    /// A person stopped it.
    #[error("it was stopped before the files of run.copy were in the tree")]
    Stopped,
}

/// A file that cannot be copied.
#[derive(Debug)]
pub struct NotCopied {
    path: PathBuf,
    why: Why,
}

impl fmt::Display for NotCopied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", shown(&self.path))?;
        // What is wrong with the file itself is said without naming it again.
        let at = |part: &Path| {
            if part == self.path {
                "it".to_owned()
            } else {
                shown(part)
            }
        };
        match &self.why {
            Why::Absent => f.write_str("it is not in the checkout"),
            Why::Link(part) => write!(f, "{} is a link", at(part)),
            Why::NeitherFileNorFolder => f.write_str("it is neither a file nor a folder"),
            Why::GitsOwn => f.write_str("it is git's own"),
            Why::NotIgnored => f.write_str("git does not ignore it"),
            Why::Tracked => f.write_str("git tracks it"),
            Why::InSubmodule(submodule) => write!(f, "{} is a submodule", shown(submodule)),
            Why::LinkInTree(part) => write!(f, "{} is a link in the tree", at(part)),
            Why::NoFolderInTree(part) => write!(f, "{} is no folder in the tree", at(part)),
            Why::NoFileInTree => f.write_str("it is no file in the tree"),
            Why::Unread(error) => write!(f, "it could not be read: {error}"),
            Why::Unwritten(error) => write!(f, "it could not be written: {error}"),
        }
    }
}

/// Why a file cannot be copied, with the part of its path that keeps it from being.
#[derive(Debug)]
pub(super) enum Why {
    Absent,
    Link(PathBuf),
    NeitherFileNorFolder,
    GitsOwn,
    NotIgnored,
    Tracked,
    InSubmodule(PathBuf),
    LinkInTree(PathBuf),
    NoFolderInTree(PathBuf),
    NoFileInTree,
    Unread(io::Error),
    Unwritten(io::Error),
}

pub(super) fn shown(path: &Path) -> String {
    plain_line(&path.to_string_lossy())
}

fn listed(refused: &[NotCopied]) -> String {
    the_first(refused, "; ")
}

/// The first of `files`, and how many more there are.
pub(super) fn the_first(files: &[impl fmt::Display], between: &str) -> String {
    let named: Vec<String> = files
        .iter()
        .take(MOST_NAMED)
        .map(ToString::to_string)
        .collect();
    let named = named.join(between);
    match files.len().saturating_sub(MOST_NAMED) {
        0 => named,
        more => format!("{named}{between}and {more} more"),
    }
}

fn size(bytes: u64) -> String {
    match bytes / MIB {
        0 => format!("{bytes} bytes"),
        mib => format!("{mib} MiB"),
    }
}

impl Trees {
    /// Copies what `paths` name in the checkout into `tree`. Each copy has the rights of its file, less
    /// those that the checkout's own folder or one on the way to the file keeps from the group or from
    /// the others. A file that is there already is replaced, and each appears whole or not at all. Before
    /// the first one is written, those are found that cannot be copied; `unfit` says what they mean for
    /// the others. Before the first copying into a tree, what stands there and git does not track is noted,
    /// unless something that is no note stands at the note's name: [`Self::clear_copied`] leaves what was
    /// found then and git still ignores. Before each copying `paths` are noted too, so that the files are
    /// cleared away also when nobody comes to that who knows by which paths they were copied.
    ///
    /// # Errors
    /// [`CopyError`] when the tree did not get every file.
    pub fn copy_into(
        &self,
        tree: &Path,
        paths: &CopiedPaths,
        unfit: Unfit,
        time: Duration,
        stop: &AtomicBool,
    ) -> Result<(), CopyError> {
        let copying = Copying::new(&self.checkout, tree, time, stop);
        let Found { files, mut refused } = copying.look(paths, LIMITS)?;
        let files = copying.fit(files, &mut refused)?;
        if !files.is_empty() && (refused.is_empty() || unfit == Unfit::IsLeftOut) {
            Note::take(tree, &copying.git, paths)?;
            refused.extend(copying.put_all(&files)?);
        }
        if refused.is_empty() {
            Ok(())
        } else {
            Err(CopyError::Refused(refused))
        }
    }

    /// Removes what a process left in `tree` that ended while it copied a file.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn clear_unfinished_copy(&self, tree: &Path) -> Result<(), TreeError> {
        let unfinished = format!(":(glob)**/{UNFINISHED}");
        let clean = ["clean", "--quiet", "-ffdx", "--", &unfinished];
        git(tree, clean).map(drop)
    }
}

/// How much is copied at most.
#[derive(Debug, Clone, Copy)]
pub(super) struct Limits {
    pub(super) files: usize,
    pub(super) bytes: u64,
}

/// The files that are there to be copied, by their paths and with their rights, and what is not.
#[derive(Debug)]
pub(super) struct Found {
    pub(super) files: BTreeMap<PathBuf, u32>,
    pub(super) refused: Vec<NotCopied>,
}

/// The time that a copying is given, unless it is stopped before.
#[derive(Debug, Clone, Copy)]
pub(super) struct TimeGiven<'a> {
    began: Instant,
    time: Duration,
    pub(super) stop: &'a AtomicBool,
}

impl TimeGiven<'_> {
    /// The time that is left.
    pub(super) fn goes_on(&self) -> Result<Duration, CopyError> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(CopyError::Stopped);
        }
        let left = self.time.saturating_sub(self.began.elapsed());
        if left.is_zero() {
            return Err(CopyError::OutOfTime);
        }
        Ok(left)
    }
}

/// One copying from a checkout into a tree.
pub(super) struct Copying<'a> {
    checkout: &'a Path,
    tree: &'a Path,
    time: TimeGiven<'a>,
    git: Asking<'a>,
}

impl<'a> Copying<'a> {
    pub(super) fn new(
        checkout: &'a Path,
        tree: &'a Path,
        time: Duration,
        stop: &'a AtomicBool,
    ) -> Self {
        let time = TimeGiven {
            began: Instant::now(),
            time,
            stop,
        };
        Self {
            checkout,
            tree,
            time,
            git: Asking { tree, time },
        }
    }

    /// Looks at everything that `paths` lead to in the checkout, and opens no file.
    pub(super) fn look(&self, paths: &CopiedPaths, limits: Limits) -> Result<Found, CopyError> {
        let mut found = Found {
            files: BTreeMap::new(),
            refused: Vec::new(),
        };
        let mut bytes = 0_u64;
        let mut left = Vec::new();
        for path in paths.iter() {
            match standing_in(self.checkout, path) {
                Ok(standing) => left.push((PathBuf::from(path.as_str()), standing)),
                Err(why) => found.refused.push(NotCopied {
                    path: path.as_str().into(),
                    why,
                }),
            }
        }
        while let Some((path, standing)) = left.pop() {
            self.time.goes_on()?;
            if let Some(why) = unfit(&path, &standing) {
                found.refused.push(NotCopied { path, why });
                continue;
            }
            if standing.is_dir() {
                match self.within(&path) {
                    Ok(held) => left.extend(held),
                    Err(error) => found.refused.push(NotCopied {
                        path,
                        why: Why::Unread(error),
                    }),
                }
                continue;
            }
            let mode = standing.permissions().mode() & 0o777;
            if found.files.insert(path, mode).is_none() {
                bytes = bytes.saturating_add(standing.len());
            }
            if found.files.len() > limits.files {
                return Err(CopyError::Many(limits.files));
            }
            if bytes > limits.bytes {
                return Err(CopyError::Large(limits.bytes));
            }
        }
        Ok(found)
    }

    /// What the folder `path` of the checkout holds.
    fn within(&self, path: &Path) -> io::Result<Vec<(PathBuf, Metadata)>> {
        fs::read_dir(self.checkout.join(path))?
            .map(|entry| {
                let entry = entry?;
                Ok((path.join(entry.file_name()), entry.metadata()?))
            })
            .collect()
    }

    /// Those of `files` that the tree can get without a commit taking them along. The others are added
    /// to `refused`.
    fn fit(
        &self,
        files: BTreeMap<PathBuf, u32>,
        refused: &mut Vec<NotCopied>,
    ) -> Result<BTreeMap<PathBuf, u32>, CopyError> {
        if files.is_empty() {
            return Ok(files);
        }
        let index = self.git.index()?;
        let mut placed = Vec::new();
        for (path, mode) in files {
            let place = place_in(self.tree, &path)
                .and_then(|place| index.forbids(&place).map_or(Ok(place), Err));
            match place {
                Ok(place) => placed.push((path, mode, place)),
                Err(why) => refused.push(NotCopied { path, why }),
            }
        }
        let ignored = self.git.ignored(placed.iter().map(|(_, _, place)| place))?;
        let mut fit = BTreeMap::new();
        for (path, mode, place) in placed {
            if ignored.contains(place.as_os_str().as_bytes()) {
                fit.insert(path, mode);
            } else {
                refused.push(NotCopied {
                    path,
                    why: Why::NotIgnored,
                });
            }
        }
        Ok(fit)
    }

    /// Writes `files` into the tree. Answers those that could not be read or written.
    pub(super) fn put_all(
        &self,
        files: &BTreeMap<PathBuf, u32>,
    ) -> Result<Vec<NotCopied>, CopyError> {
        let placing = Placing {
            checkout: self.checkout,
            tree: self.tree,
        };
        let mut refused = Vec::new();
        for (path, mode) in files {
            self.time.goes_on()?;
            if let Err(why) = placing.put(path, *mode) {
                refused.push(NotCopied {
                    path: path.clone(),
                    why,
                });
            }
        }
        Ok(refused)
    }
}

/// What stands at `path` in the checkout, with no link on the way there.
fn standing_in(checkout: &Path, path: &CopiedPath) -> Result<Metadata, Why> {
    let mut at = PathBuf::new();
    let mut found = Err(Why::Absent);
    for part in path.parts() {
        at.push(part);
        let standing = fs::symlink_metadata(checkout.join(&at)).map_err(|error| {
            if is_absence(&error) {
                Why::Absent
            } else {
                Why::Unread(error)
            }
        })?;
        if standing.is_symlink() {
            return Err(Why::Link(at));
        }
        found = Ok(standing);
    }
    found
}

/// Why neither the file nor what is in the folder that stands at `path` of the checkout is copied.
fn unfit(path: &Path, standing: &Metadata) -> Option<Why> {
    let name = path.file_name().map(OsStr::to_string_lossy);
    if name.is_some_and(|name| is_gits_own(&name)) {
        Some(Why::GitsOwn)
    } else if standing.is_symlink() {
        Some(Why::Link(path.to_owned()))
    } else if standing.is_file() || standing.is_dir() {
        None
    } else {
        Some(Why::NeitherFileNorFolder)
    }
}

/// The path that a file copied to `path` has in the tree, as the disk spells what is there of it, where
/// folders lead to it and nothing but a file is in its place.
fn place_in(tree: &Path, path: &Path) -> Result<PathBuf, Why> {
    let mut at = PathBuf::new();
    let mut there = PathBuf::new();
    for part in path {
        at.push(part);
        let standing = match fs::symlink_metadata(tree.join(&at)) {
            Ok(standing) => standing,
            Err(error) if error.kind() == io::ErrorKind::NotFound => break,
            Err(error) => return Err(Why::Unwritten(error)),
        };
        if standing.is_symlink() {
            return Err(Why::LinkInTree(at));
        }
        if at != path && !standing.is_dir() {
            return Err(Why::NoFolderInTree(at));
        }
        if at == path && !standing.is_file() {
            return Err(Why::NoFileInTree);
        }
        there.push(part);
    }
    // A disk can find a file or a folder by another spelling than its own, and git knows it by its own.
    let spelled = || {
        let tree = fs::canonicalize(tree)?;
        let place = fs::canonicalize(tree.join(&there))?;
        Ok(place.strip_prefix(tree).map(Path::to_owned))
    };
    match spelled() {
        Ok(Ok(mut place)) => {
            place.extend(path.iter().skip(there.iter().count()));
            Ok(place)
        }
        Ok(Err(_)) => Ok(path.to_owned()),
        Err(error) => Err(Why::Unwritten(error)),
    }
}
