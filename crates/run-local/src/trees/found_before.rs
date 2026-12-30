//! What stood in a tree before anything was copied there, noted, so that it is told apart from the copies
//! that somebody makes afterwards.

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

/// What git did not track in a tree, by the paths it named, each ended by a zero byte in the file. One that
/// ends with '/' stands for all that is in the folder.
///
/// The directory of the note outlives a run, and an agent can leave anything there. Only a regular file is
/// a note. One that an agent wrote there cannot be told from this one, and a tree whose note it took away
/// cannot be told from one that never had any.
pub(super) struct Note {
    at: PathBuf,
    entries: BTreeSet<Vec<u8>>,
}

impl Note {
    /// The note of `tree`; none when it has none, which reads as nothing copied there since it was last
    /// cleared. Where something else took its place the note is lost, and this one names nothing: all that
    /// git ignores then counts as new since the copying, so that a copy is rather cleared than left.
    pub(super) fn of(tree: &Path) -> Result<Option<Self>, TreeError> {
        let at = gits_own_of(tree)?.join(NOTE);
        let noted = match read_note(&at) {
            Ok(noted) => noted.unwrap_or_default(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(not_cleared(&at, &error)),
        };
        let entries = noted.split(|byte| *byte == 0);
        let entries = entries.filter(|entry| !entry.is_empty());
        let entries = entries.map(|entry| in_one_form(entry).into_owned());
        let entries = entries.collect();
        Ok(Some(Self { at, entries }))
    }

    /// Notes what stands in `tree` now. A note that is there already stays as it is: what was copied since
    /// may have been copied on by an agent. Where something else stands at its name, nobody can say what
    /// was copied on before: a folder stays there, and the note that takes the place of all else names
    /// nothing.
    pub(super) fn take(tree: &Path, git: &Asking<'_>) -> Result<(), CopyError> {
        let gits_own = gits_own_of(tree).map_err(unnoted)?;
        let note = gits_own.join(NOTE);
        let entries = match standing_at(&note).map_err(CopyError::Unnoted)? {
            // A folder reads as a note that names nothing, and no file takes its place in one step: with
            // nothing there in between, the tree would pass for one that nothing was copied into.
            Some(standing) if standing.is_file() || standing.is_dir() => return Ok(()),
            Some(_) => Vec::new(),
            None => {
                let mut look = git_command(tree);
                look.args(EVERY_FILE_GIT_DOES_NOT_TRACK);
                let unanswered = || CopyError::Unnoted(io::Error::other("git gave no answer"));
                let said = git.asked(look, None)?.ok_or_else(unanswered)?;
                let said = answered("status", said).map_err(unnoted)?;
                not_tracked(&said.split(|byte| *byte == 0).collect::<Vec<_>>())
            }
        };
        write_whole(&gits_own.join(UNFINISHED), &note, &entries).map_err(CopyError::Unnoted)
    }

    /// Whether `path`, which ends with '/' when a folder is there, or a folder it is in was noted.
    pub(super) fn has(&self, path: &[u8]) -> bool {
        let path = &*in_one_form(path);
        let is_folder = |end: &usize| path[..*end].ends_with(b"/");
        let mut folders = (1..path.len()).filter(is_folder);
        self.entries.contains(path) || folders.any(|end| self.entries.contains(&path[..end]))
    }

    /// Whether anything in `folder`, a path that ends with '/', was noted.
    pub(super) fn reaches_into(&self, folder: &[u8]) -> bool {
        let folder = &*in_one_form(folder);
        let from = (Bound::Included(folder), Bound::Unbounded);
        let next = self.entries.range::<[u8], _>(from).next();
        folder.ends_with(b"/") && next.is_some_and(|entry| entry.starts_with(folder))
    }

    /// Frees the name of the note, whatever stands there.
    pub(super) fn remove(self) -> Result<(), TreeError> {
        take_away(&self.at).map_err(|error| not_cleared(&self.at, &error))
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

fn write_whole(unfinished: &Path, note: &Path, entries: &[Vec<u8>]) -> io::Result<()> {
    take_away(unfinished)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(unfinished)?;
    for entry in entries {
        file.write_all(entry)?;
        file.write_all(&[0])?;
    }
    file.sync_all()?;
    fs::rename(unfinished, note)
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
