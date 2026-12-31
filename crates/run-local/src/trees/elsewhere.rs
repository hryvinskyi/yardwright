//! What was copied into a tree, known again under another name by what it holds.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::{self, DirEntry, File};
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use yw_domain::run::copied::{CopiedPath, is_gits_own};

use super::cleared::standing_at;
use super::found_before::Note;
use super::git::{answered, git_command, run};
use super::kept_out::fed;
use super::{TreeError, Trees};

/// The name git has for what a file holds.
type Id = Vec<u8>;

/// A file by its path, and the ids of what it holds: as git would store it at that path, and as it is.
type Named<'f> = (&'f [u8], [Id; 2]);

/// The files at the copied places of one directory that hold anything and can be read.
struct CopiedFiles<'a> {
    dir: &'a Path,
    /// Their paths there, and how many bytes each holds.
    files: Vec<(PathBuf, u64)>,
}

impl CopiedFiles<'_> {
    /// Whether one of them holds just what the file `path` holds, as far as both can be read. That is
    /// read only when one of them is as long.
    fn hold_what_is_in(&self, path: &Path, bytes: u64) -> bool {
        let as_long = self.files.iter().filter(|(_, length)| *length == bytes);
        let mut as_long = as_long.peekable();
        if as_long.peek().is_none() {
            return false;
        }
        let Ok(held) = fs::read(path) else {
            return false;
        };
        as_long.any(|(file, _)| fs::read(self.dir.join(file)).is_ok_and(|copied| copied == held))
    }
}

impl Trees {
    /// Those of `files`, by their paths in `tree`, that hold just what a copied file holds: one that
    /// stands at its place in the tree, or in the checkout. What cannot be read cannot be compared, and is
    /// left out.
    pub(super) fn same_as_copied(&self, tree: &Path, mut files: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
        if files.is_empty() {
            return files;
        }
        let copied = self.copied_files(tree);
        files.retain(|file| {
            let path = tree.join(OsStr::from_bytes(file));
            let Ok(Some(standing)) = standing_at(&path) else {
                return false;
            };
            let is_same = |copied: &CopiedFiles<'_>| copied.hold_what_is_in(&path, standing.len());
            standing.is_file() && copied.iter().any(is_same)
        });
        files
    }

    /// Those of `files`, which git takes for new in `tree`, that are copies and no work: they hold just what
    /// a copied file holds, and the commit of the tree does not hold it too. What that holds, under any
    /// name, is known to all who have the branch.
    pub(super) fn copies_among(
        &self,
        tree: &Path,
        files: Vec<Vec<u8>>,
    ) -> Result<Vec<Vec<u8>>, TreeError> {
        let files = self.same_as_copied(tree, files);
        if files.is_empty() {
            return Ok(files);
        }
        let held = held_by(tree, "HEAD")?;
        let same: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
        let copies = ids_of(tree, &same)?.into_iter();
        Ok(copies
            .filter(|(_, ids)| !ids.iter().any(|id| held.contains(id)))
            .map(|(file, _)| file.to_vec())
            .collect())
    }

    /// The files at `entries` of `tree`, and in the folders among them, that are new since the `note` was
    /// taken and as long as a copied file. No link is followed. A folder can hold all that a build makes,
    /// so the others are dropped as they are met, and none is opened.
    pub(super) fn as_long_and_new(
        &self,
        tree: &Path,
        note: &Note,
        entries: Vec<Vec<u8>>,
    ) -> Vec<Vec<u8>> {
        let copied = self.copied_files(tree);
        let lengths = copied.iter().flat_map(|copied| &copied.files);
        let lengths: BTreeSet<u64> = lengths.map(|(_, bytes)| *bytes).collect();
        let mut found = Vec::new();
        let mut look_at = |path: Vec<u8>, folders: &mut Vec<Vec<u8>>| {
            if note.has(&path) {
                return;
            }
            let Ok(Some(standing)) = standing_at(&place_of(tree, &path)) else {
                return;
            };
            if standing.is_dir() {
                folders.push(path);
            } else if standing.is_file() && lengths.contains(&standing.len()) {
                found.push(path);
            }
        };
        let mut folders = Vec::new();
        for entry in entries {
            look_at(entry, &mut folders);
        }
        while let Some(folder) = folders.pop() {
            for path in within(&place_of(tree, &folder), &folder) {
                look_at(path, &mut folders);
            }
        }
        found
    }

    /// The ids of what the copied files hold, as git would store each at its place and as it is.
    pub(super) fn copied_ids(&self, tree: &Path) -> Result<BTreeSet<Id>, TreeError> {
        let mut found = BTreeSet::new();
        for CopiedFiles { dir, files } in self.copied_files(tree) {
            let files = files.iter().map(|(file, _)| file.as_os_str().as_bytes());
            let ids = ids_of(dir, &files.collect::<Vec<_>>())?;
            found.extend(ids.into_iter().flat_map(|(_, ids)| ids));
        }
        Ok(found)
    }

    /// The copied files as they are now in `tree` and in the checkout, where one still is when the tree
    /// has it under another name only.
    fn copied_files<'a>(&'a self, tree: &'a Path) -> [CopiedFiles<'a>; 2] {
        [tree, &self.checkout].map(|dir| CopiedFiles {
            dir,
            files: self
                .copied
                .iter()
                .flat_map(|path| files_at(dir, path))
                .collect(),
        })
    }
}

/// The files that hold anything at `path` of `dir`, and how many bytes each does. No link is followed.
/// What cannot be opened or listed is left out: it may be another user's, or gone since it was found.
fn files_at(dir: &Path, path: &CopiedPath) -> Vec<(PathBuf, u64)> {
    let mut place = PathBuf::new();
    for part in path.parts() {
        place.push(part);
        match standing_at(&dir.join(&place)) {
            Ok(Some(standing)) if !standing.is_symlink() => {}
            Ok(_) | Err(_) => return Vec::new(),
        }
    }
    let mut files = Vec::new();
    let mut left = vec![place];
    while let Some(path) = left.pop() {
        let at = dir.join(&path);
        let Ok(Some(standing)) = standing_at(&at) else {
            continue;
        };
        if standing.is_dir() {
            let Ok(entries) = fs::read_dir(at) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                if !is_gits_own(&name.to_string_lossy()) {
                    left.push(path.join(name));
                }
            }
        } else if standing.is_file() && standing.len() > 0 && File::open(at).is_ok() {
            files.push((path, standing.len()));
        }
    }
    files
}

/// Where `path` of `tree` is, which ends with '/' when it is a folder's.
pub(super) fn place_of(tree: &Path, path: &[u8]) -> PathBuf {
    // With the '/' the system would follow a link that came into the folder's place.
    tree.join(OsStr::from_bytes(path.strip_suffix(b"/").unwrap_or(path)))
}

/// What the folder `at`, which is `path` in its tree, holds, a folder with a '/' at its end; nothing when it
/// is a repository or cannot be listed.
fn within(at: &Path, path: &[u8]) -> impl Iterator<Item = Vec<u8>> {
    let entries = (!is_repository(at)).then(|| fs::read_dir(at).ok());
    let entries = entries.flatten().into_iter().flatten().flatten();
    entries.map(move |entry| path_in(path, &entry))
}

/// What the folder `path` of `tree` holds, as [`within`] names it, whether it is a repository or not.
pub(super) fn all_in(tree: &Path, path: &[u8]) -> io::Result<Vec<Vec<u8>>> {
    let entries = fs::read_dir(place_of(tree, path))?;
    entries.map(|entry| Ok(path_in(path, &entry?))).collect()
}

/// The path of `entry` in the folder `path`, which ends with '/' as the answer does when it is a folder.
fn path_in(path: &[u8], entry: &DirEntry) -> Vec<u8> {
    let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
    let end: &[u8] = if is_folder { b"/" } else { b"" };
    [path, entry.file_name().as_bytes(), end].concat()
}

/// Whether git takes `folder` for a repository: what is called like git's own directory can be anything.
fn is_repository(folder: &Path) -> bool {
    let own = folder.join(".git");
    if !matches!(standing_at(&own), Ok(Some(_))) {
        return false;
    }
    let ask = [OsStr::new("rev-parse"), OsStr::new("--resolve-git-dir")];
    let asked = run(folder, ask.into_iter().chain([own.as_os_str()]));
    asked.is_ok_and(|answer| answer.status.success())
}

/// What git calls what each of `files` of `dir` holds. One that goes away while git reads is left out.
fn ids_of<'f>(dir: &Path, files: &[&'f [u8]]) -> Result<Vec<Named<'f>>, TreeError> {
    // Git stops at the first file it cannot open and names none of those after it.
    if let Ok(ids) = named_at_once(dir, files) {
        return Ok(ids);
    }
    let mut found = Vec::new();
    for file in files {
        match named_at_once(dir, &[*file]) {
            Ok(ids) => found.extend(ids),
            Err(error) if can_be_read(&dir.join(OsStr::from_bytes(file))) => return Err(error),
            Err(error) => tracing::debug!(%error, "a file went away before git could read it"),
        }
    }
    Ok(found)
}

fn can_be_read(path: &Path) -> bool {
    let is_file = matches!(standing_at(path), Ok(Some(standing)) if standing.is_file());
    is_file && File::open(path).is_ok()
}

/// The answer of [`ids_of`] when git can read every file, or why it does not name them all.
fn named_at_once<'f>(dir: &Path, files: &[&'f [u8]]) -> Result<Vec<Named<'f>>, TreeError> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let mut paths = Vec::new();
    for file in files {
        // Git reads a path in a line, where any byte of a name can be given by its number.
        paths.push(b'"');
        paths.extend(
            file.iter()
                .flat_map(|byte| format!("\\{byte:03o}").into_bytes()),
        );
        paths.extend(b"\"\n");
    }
    let hashed = |options: &[&str]| -> Result<Vec<Id>, TreeError> {
        let mut hash = git_command(dir);
        hash.args(["hash-object", "--stdin-paths"]).args(options);
        let ids = fed(&mut hash, "hash-object", &paths)?;
        Ok(ids
            .split(|byte| *byte == b'\n')
            .filter(|id| !id.is_empty())
            .map(<[u8]>::to_vec)
            .collect())
    };
    let as_stored = hashed(&[])?;
    let as_it_is = hashed(&["--no-filters"])?;
    let ids = as_stored.into_iter().zip(as_it_is);
    let ids = ids.map(|(stored, plain)| [stored, plain]);
    Ok(files.iter().copied().zip(ids).collect())
}

/// The ids of all that `commit` holds, as it was made and not as something stands in for it here.
pub(super) fn held_by(tree: &Path, commit: &str) -> Result<BTreeSet<Id>, TreeError> {
    let list = git_command(tree)
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .args(["ls-tree", "-r", "-z", commit])
        .stdin(Stdio::null())
        .output()?;
    let list = answered("ls-tree", list)?;
    let entries = list.split(|byte| *byte == 0);
    Ok(entries
        .filter_map(|entry| entry.split(|byte| *byte == b'\t').next())
        .filter_map(|about| about.rsplit(|byte| *byte == b' ').next())
        .map(<[u8]>::to_vec)
        .collect())
}
