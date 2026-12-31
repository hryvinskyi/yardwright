//! What stood in a tree before anything was copied there, and where files were copied to since, noted, so
//! that whoever clears the tree tells the two apart, also when the run that copied them was killed.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::ops::Bound;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::str;

use nix::libc::{O_NOFOLLOW, O_NONBLOCK};
use unicode_normalization::UnicodeNormalization as _;

use yw_domain::run::copied::{CopiedPath, CopiedPaths};

use super::TreeError;
use super::cleared::{not_cleared, standing_at};
use super::copied::CopyError;
use super::git::{answered, git_command, run};
use super::known_to_git::Asking;

/// The note's name in the directory that git keeps for the tree: no commit takes it there, and it goes
/// with the tree.
const NOTE: &str = "yw-found-before-copying";

/// What the note is called while it is written.
const UNFINISHED: &str = "yw-found-before-copying.unfinished";

/// Has git name every file that it does not track, new or ignored. A folder that it ignores as a whole
/// and a repository within the tree are named, and nothing in them is.
pub(super) const EVERY_FILE_GIT_DOES_NOT_TRACK: [&str; 7] = [
    "status",
    "--porcelain",
    "-z",
    "--no-renames",
    "--untracked-files=all",
    "--ignored=matching",
    "--ignore-submodules=all",
];

/// What an entry of the note begins with that names something found in the tree.
const FOUND: &str = "found ";

/// What an entry of the note begins with that names a path of `run.copy`.
const COPIED: &str = "copied ";

/// What git did not track in a tree before the first file was copied into it, by the paths it named, and the
/// paths of `run.copy` that files were copied by since. A path found that ends with '/' stands for all that
/// is in the folder. In the file each entry says which of the two it is and is ended by a zero byte. One that
/// says neither counts for nothing.
///
/// The directory of the note outlives a run, and an agent can leave anything there. Only a regular file is
/// a note. One that an agent wrote there cannot be told from this one, and a tree whose note it took away
/// cannot be told from one that never had any.
pub(super) struct Note {
    at: PathBuf,
    found: BTreeSet<Vec<u8>>,
    copied: BTreeSet<CopiedPath>,
}

impl Note {
    /// The note of `tree`; none when it has none, which reads as nothing copied there since it was last
    /// cleared. Where something else took its place the note is lost, and this one names nothing: all that
    /// git ignores then counts as new since the copying, so that a copy is rather cleared than left.
    pub(super) fn of(tree: &Path) -> Result<Option<Self>, TreeError> {
        let at = gits_own_of(tree)?.join(NOTE);
        match read_note(&at) {
            Ok(noted) => Ok(Some(Self::read(at, &noted.unwrap_or_default()))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(not_cleared(&at, &error)),
        }
    }

    /// The note `at` this place, which holds what was `noted`.
    fn read(at: PathBuf, noted: &[u8]) -> Self {
        let entries = || noted.split(|byte| *byte == 0);
        let found = entries().filter_map(|entry| entry.strip_prefix(FOUND.as_bytes()));
        let copied = entries().filter_map(|entry| entry.strip_prefix(COPIED.as_bytes()));
        let copied = copied.filter_map(|path| str::from_utf8(path).ok());
        Self {
            found: found.map(|path| in_one_form(path).into_owned()).collect(),
            copied: copied
                .filter_map(|path| CopiedPath::parse(path).ok())
                .collect(),
            at,
        }
    }

    /// Notes what stands in `tree` now, and that files are copied there by `paths` next. Of a note that is
    /// there already, what it found stays as it is: what was copied since may have been copied on by an
    /// agent. Where something else stands at its name, nobody can say what was copied on before: a folder
    /// stays there, and the note that takes the place of all else found nothing.
    pub(super) fn take(
        tree: &Path,
        git: &Asking<'_>,
        paths: &CopiedPaths,
    ) -> Result<(), CopyError> {
        let gits_own = gits_own_of(tree).map_err(unnoted)?;
        let at = gits_own.join(NOTE);
        let standing = standing_at(&at).map_err(CopyError::Unnoted)?;
        let mut note = match &standing {
            // A folder reads as a note that names nothing, and no file takes its place in one step: with
            // nothing there in between, the tree would pass for one that nothing was copied into.
            Some(standing) if standing.is_dir() => return Ok(()),
            Some(_) => {
                let noted = read_note(&at).map_err(CopyError::Unnoted)?;
                Self::read(at, &noted.unwrap_or_default())
            }
            None => {
                let mut look = git_command(tree);
                look.args(EVERY_FILE_GIT_DOES_NOT_TRACK);
                let unanswered = || CopyError::Unnoted(io::Error::other("git gave no answer"));
                let said = git.asked(look, None)?.ok_or_else(unanswered)?;
                let said = answered("status", said).map_err(unnoted)?;
                let found = not_tracked(&said.split(|byte| *byte == 0).collect::<Vec<_>>());
                Self {
                    at,
                    found: found.into_iter().collect(),
                    copied: BTreeSet::new(),
                }
            }
        };
        let is_noted = standing.is_some_and(|standing| standing.is_file());
        if is_noted && paths.iter().all(|path| note.copied.contains(path)) {
            return Ok(());
        }
        note.copied.extend(paths.iter().cloned());
        let unfinished = gits_own.join(UNFINISHED);
        note.write_whole(&unfinished).map_err(CopyError::Unnoted)
    }

    /// The paths that files were copied by into the tree since it was last cleared.
    pub(super) const fn copied(&self) -> &BTreeSet<CopiedPath> {
        &self.copied
    }

    /// Whether `path`, which ends with '/' when a folder is there, or a folder it is in was found.
    pub(super) fn has(&self, path: &[u8]) -> bool {
        let path = &*in_one_form(path);
        let is_folder = |end: &usize| path[..*end].ends_with(b"/");
        let mut folders = (1..path.len()).filter(is_folder);
        self.found.contains(path) || folders.any(|end| self.found.contains(&path[..end]))
    }

    /// Whether anything in `folder`, a path that ends with '/', was found.
    pub(super) fn reaches_into(&self, folder: &[u8]) -> bool {
        let folder = &*in_one_form(folder);
        let from = (Bound::Included(folder), Bound::Unbounded);
        let next = self.found.range::<[u8], _>(from).next();
        folder.ends_with(b"/") && next.is_some_and(|entry| entry.starts_with(folder))
    }

    /// Frees the name of the note, whatever stands there.
    pub(super) fn remove(self) -> Result<(), TreeError> {
        take_away(&self.at).map_err(|error| not_cleared(&self.at, &error))
    }

    /// Writes it beside its place first, where it is `unfinished`, so that it is there whole or not at all.
    fn write_whole(&self, unfinished: &Path) -> io::Result<()> {
        take_away(unfinished)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(unfinished)?;
        let found = self.found.iter().map(|path| (FOUND, path.as_slice()));
        let copied = self.copied.iter();
        let copied = copied.map(|path| (COPIED, path.as_str().as_bytes()));
        for (kind, path) in found.chain(copied) {
            file.write_all(&[kind.as_bytes(), path, &[0]].concat())?;
        }
        file.sync_all()?;
        fs::rename(unfinished, &self.at)
    }
}

/// What the note `at` this place holds; none when something stands there that is no regular file.
fn read_note(at: &Path) -> io::Result<Option<Vec<u8>>> {
    // Without O_NONBLOCK the opening of a pipe waits for somebody who writes into it.
    let opened = OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW | O_NONBLOCK)
        .open(at);
    let mut file = match opened {
        Ok(file) => file,
        // Systems differ in the error they give for a link that is not to be followed.
        Err(error) => {
            return match standing_at(at)? {
                Some(standing) if !standing.is_file() => Ok(None),
                Some(_) | None => Err(error),
            };
        }
    };
    if !file.metadata()?.is_file() {
        return Ok(None);
    }
    let mut noted = Vec::new();
    file.read_to_end(&mut noted)?;
    Ok(Some(noted))
}

/// Deletes what stands at `place`: a folder with all that is in it, and a link without following it.
pub(super) fn take_away(place: &Path) -> io::Result<()> {
    match standing_at(place)? {
        Some(standing) if standing.is_dir() => fs::remove_dir_all(place),
        Some(_) => fs::remove_file(place),
        None => Ok(()),
    }
}

/// The `path` in the form in which a name that git lists is compared with one that is read from the disk.
/// The git of macOS may list a name composed that the disk keeps in another form, so there each name is
/// composed. Elsewhere git lists a name as the disk has it, and the path stays as it is.
fn in_one_form(path: &[u8]) -> Cow<'_, [u8]> {
    if cfg!(target_os = "macos") {
        composed(path)
    } else {
        Cow::Borrowed(path)
    }
}

/// The `path` with each name in it composed; a name that is no text stays as it is. It is for comparing
/// alone: git may compose a letter in another way.
pub(super) fn composed(path: &[u8]) -> Cow<'_, [u8]> {
    if path.is_ascii() {
        return Cow::Borrowed(path);
    }
    let names = path.split(|byte| *byte == b'/').map(|name| {
        str::from_utf8(name).map_or_else(
            |_| name.to_vec(),
            |name| name.nfc().collect::<String>().into_bytes(),
        )
    });
    Cow::Owned(names.collect::<Vec<_>>().join(&b'/'))
}

/// What git does not track, of the `entries` that it says when it is asked by
/// [`EVERY_FILE_GIT_DOES_NOT_TRACK`].
pub(super) fn not_tracked(entries: &[impl AsRef<[u8]>]) -> Vec<Vec<u8>> {
    entries
        .iter()
        .map(AsRef::as_ref)
        .filter_map(|entry: &[u8]| {
            let new = entry.strip_prefix(b"?? ");
            new.or_else(|| entry.strip_prefix(b"!! "))
        })
        .map(<[u8]>::to_vec)
        .collect()
}

/// The directory that git keeps for `tree` alone.
pub(super) fn gits_own_of(tree: &Path) -> Result<PathBuf, TreeError> {
    let ask = ["rev-parse", "--path-format=absolute", "--git-dir"];
    let said = answered("rev-parse", run(tree, ask)?)?;
    let path = said.strip_suffix(b"\n").unwrap_or(&said);
    Ok(PathBuf::from(OsStr::from_bytes(path)))
}

/// What git said stays on this machine: it can name paths and commands, and the reason of a run does not.
fn unnoted(error: TreeError) -> CopyError {
    tracing::debug!(%error, "what a tree holds could not be noted");
    CopyError::Unnoted(io::Error::other(error.diagnostic()))
}
