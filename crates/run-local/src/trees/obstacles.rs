//! What keeps the files of another commit from coming into a tree: git does not hold it, so it would be
//! lost, or git does not move it with the rest.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, Metadata};
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use yw_domain::commit::CommitSha;
use yw_run::Workplace;

use super::cleared::{id, standing_at};
use super::compared::changes;
use super::copied::the_first;
use super::found_before::{composed, gits_own_of};
use super::git::{answered, run};
use super::kept_out::{in_words, listed, untracked};
use super::known_to_git::Index;
use super::{TreeError, Trees};

/// Why the files of a commit cannot come into a tree, with the paths where it is so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Obstacle {
    /// These stand where files would come, or a folder on the way to them, and git does not hold them,
    /// ignored or not.
    NotInGit(Vec<String>),
    /// These stand where files would come and where files are copied into the tree.
    Copied(Vec<String>),
    /// These submodules are at another commit or hold changes of their own, or would become submodules
    /// with the work that is saved.
    Submodules(Vec<String>),
    /// A git that is at work in the tree, or one that was killed there, holds the index by this file.
    Locked(String),
}

impl fmt::Display for Obstacle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInGit(paths) => write!(
                f,
                "git does not hold what stands in the place of files that would come back: {}",
                the_first(paths, ", ")
            ),
            Self::Copied(paths) => write!(
                f,
                "files would come back where run.copy puts its own: {}",
                the_first(paths, ", ")
            ),
            Self::Submodules(paths) => write!(
                f,
                "git does not bring back the files of a submodule, and these are not as they were: {}",
                the_first(paths, ", ")
            ),
            Self::Locked(file) => write!(
                f,
                "a git that works in the worktree, or one that was killed there, holds {file}, which is to be removed once no git works there"
            ),
        }
    }
}

impl Trees {
    /// What keeps the files of the commit `to` from coming back into the tree of `place`; nothing when
    /// the way is free. A change of a file that git tracks is no obstacle, since [`Self::rescue`] saves
    /// it. A file that holds just what would come back is one all the same: nobody can say here whose it
    /// is. Changes nothing.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say, or the tree cannot be read.
    pub fn obstacles_to(
        &self,
        place: &Workplace,
        to: &CommitSha,
    ) -> Result<Vec<Obstacle>, TreeError> {
        self.obstacles_beside(&place.tree, to, &BTreeSet::new())
    }

    /// What keeps every commit from being made in the tree of `place`: the lock of another git.
    ///
    /// # Errors
    /// [`TreeError`] when git does not say where it would be, or it cannot be looked for.
    pub fn lock_in(&self, place: &Workplace) -> Result<Option<Obstacle>, TreeError> {
        locked(&place.tree)
    }

    /// What keeps the files of `to` from coming into `tree`, but for the files at the `known` paths, each
    /// name composed: a commit holds them.
    pub(super) fn obstacles_beside(
        &self,
        tree: &Path,
        to: &CommitSha,
        known: &BTreeSet<Vec<u8>>,
    ) -> Result<Vec<Obstacle>, TreeError> {
        let index = answered("ls-files", run(tree, ["ls-files", "--stage", "-z"])?)?;
        let index = Index::read(tree, &index);
        let mut disk = Disk::of(tree);
        let (mut not_in_git, mut copied) = (BTreeSet::new(), BTreeSet::new());
        for file in files_of(tree, to)? {
            let path = Path::new(OsStr::from_bytes(&file));
            let Some(found) = disk.on_the_way_to(path)? else {
                continue;
            };
            let is_copied = self.is_at_a_place(&file);
            let is_known = known.contains(&*composed(found.place.as_os_str().as_bytes()));
            let not_held = if found.is_folder {
                not_held_in(tree, &found.place)?
            } else if index.forbids(&found.place).is_some() || !is_copied && is_known {
                continue;
            } else {
                vec![found.place.as_os_str().as_bytes().to_vec()]
            };
            for standing in not_held {
                let paths = if is_copied || self.is_at_a_place(&standing) {
                    &mut copied
                } else {
                    &mut not_in_git
                };
                paths.insert(in_words(&standing));
            }
        }
        let obstacles = [
            Obstacle::NotInGit(not_in_git.into_iter().collect()),
            Obstacle::Copied(copied.into_iter().collect()),
            Obstacle::Submodules(submodules_unlike(tree, to)?.into_iter().collect()),
        ];
        let is_there = |obstacle: &Obstacle| match obstacle {
            Obstacle::NotInGit(paths) | Obstacle::Copied(paths) | Obstacle::Submodules(paths) => {
                !paths.is_empty()
            }
            Obstacle::Locked(_) => true,
        };
        Ok(obstacles.into_iter().filter(is_there).collect())
    }
}

/// That git cannot write the index of `tree`, while a file there keeps it for another git.
pub(super) fn locked(tree: &Path) -> Result<Option<Obstacle>, TreeError> {
    let lock = gits_own_of(tree)?.join("index.lock");
    let is_there = standing_at(&lock)?.is_some();
    Ok(is_there.then(|| Obstacle::Locked(lock.display().to_string())))
}

/// The files and links that `commit` holds.
fn files_of(tree: &Path, commit: &CommitSha) -> Result<Vec<Vec<u8>>, TreeError> {
    let list = ["ls-tree", "-r", "-z", "--full-tree", commit.as_str()];
    let entries = listed(tree, "ls-tree", &list)?;
    let files = entries
        .iter()
        .filter(|entry| !entry.starts_with(b"160000 "));
    let paths = files.filter_map(|entry| entry.splitn(2, |byte| *byte == b'\t').nth(1));
    Ok(paths.map(<[u8]>::to_vec).collect())
}

/// What stands in the `folder` of `tree` and is not in the index, ignored or not.
fn not_held_in(tree: &Path, folder: &Path) -> Result<Vec<Vec<u8>>, TreeError> {
    let list = ["--literal-pathspecs", "ls-files", "--others", "-z", "--"];
    let list = list.map(OsStr::new).into_iter().chain([folder.as_os_str()]);
    let said = answered("ls-files", run(tree, list)?)?;
    let files = said.split(|byte| *byte == 0);
    Ok(files
        .filter(|file| !file.is_empty())
        .map(<[u8]>::to_vec)
        .collect())
}

/// The submodules of `tree` that are not as `commit` has them, and the repositories within it that git
/// takes for new.
fn submodules_unlike(tree: &Path, commit: &CommitSha) -> Result<BTreeSet<String>, TreeError> {
    let compare = ["--ignore-submodules=none", commit.as_str(), "--"];
    let changed = changes(tree, "diff-index", &compare)?.into_iter();
    let changed = changed
        .filter(|change| change.before.is_submodule() || change.after.is_submodule())
        .map(|change| change.path);
    let new = untracked(tree, &[])?.into_iter();
    let new = new.filter(|path| path.ends_with(b"/"));
    Ok(changed.chain(new).map(|path| in_words(&path)).collect())
}

/// What stands somewhere in a tree.
pub(super) struct Found {
    /// Where, as the disk spells it.
    place: PathBuf,
    is_folder: bool,
}

/// The files of a tree under the names that the disk has for them: it may find one by another spelling.
pub(super) struct Disk<'a> {
    tree: &'a Path,
    /// The names in each folder that was read.
    names: BTreeMap<PathBuf, BTreeSet<OsString>>,
}

impl<'a> Disk<'a> {
    pub(super) fn of(tree: &'a Path) -> Self {
        Self {
            tree,
            names: BTreeMap::new(),
        }
    }

    /// Whether a file or a link stands at `path`, under just this name.
    pub(super) fn holds(&mut self, path: &Path) -> io::Result<bool> {
        let bytes = |path: &Path| composed(path.as_os_str().as_bytes()).into_owned();
        let found = self.on_the_way_to(path)?;
        Ok(found.is_some_and(|found| !found.is_folder && bytes(&found.place) == bytes(path)))
    }

    /// What stands at `path`, or the first thing on the way there that is no folder. No link is followed.
    fn on_the_way_to(&mut self, path: &Path) -> io::Result<Option<Found>> {
        let mut place = PathBuf::new();
        let mut parts = path.iter().peekable();
        while let Some(part) = parts.next() {
            let Some(standing) = standing_at(&self.tree.join(&place).join(part))? else {
                return Ok(None);
            };
            let name = self.spelled(&place, part, &standing)?;
            place.push(name);
            let is_folder = standing.is_dir();
            if !is_folder || parts.peek().is_none() {
                return Ok(Some(Found { place, is_folder }));
            }
        }
        Ok(None)
    }

    /// The name that the disk has for what it finds as `name` in `folder`.
    fn spelled(
        &mut self,
        folder: &Path,
        name: &OsStr,
        standing: &Metadata,
    ) -> io::Result<OsString> {
        let at = self.tree.join(folder);
        let names = match self.names.entry(folder.to_owned()) {
            Entry::Occupied(read) => read.into_mut(),
            Entry::Vacant(unread) => {
                let names = fs::read_dir(&at)?.map(|entry| Ok(entry?.file_name()));
                unread.insert(names.collect::<io::Result<_>>()?)
            }
        };
        if names.contains(name) {
            return Ok(name.to_owned());
        }
        for other in names.iter() {
            if standing_at(&at.join(other))?.is_some_and(|other| id(&other) == id(standing)) {
                return Ok(other.clone());
            }
        }
        Ok(name.to_owned())
    }
}
