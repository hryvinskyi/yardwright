//! Files that may be otherwise than the commit has them while git says that nothing is changed.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::process::Stdio;

use yw_domain::commit::CommitSha;

use super::TreeError;
use super::copied::the_first;
use super::git::git_command;
use super::kept_out::{in_words, listed};

/// The lengths of an id of git, in hexadecimal digits.
const IDS: [usize; 2] = [40, 64];

/// Such files of a tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Overlooked {
    /// Those that git is told not to look at.
    marked: Vec<String>,
    /// Those with the attribute `ident` in which a `$Id: …$` holds neither an id nor what the commit has
    /// there. Git compares such a place as `$Id$`, whatever stands in it.
    annotated: Vec<String>,
}

impl Overlooked {
    /// Those in the tree whose top is `top`, which stands at `commit`.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot name the files, or one cannot be read.
    pub(super) fn of(top: &Path, commit: &CommitSha) -> Result<Self, TreeError> {
        let mut overlooked = Self::default();
        for entry in listed(top, "ls-files", &["ls-files", "-v", "-z"])? {
            // A letter and a space stand before the name.
            let [letter, _, name @ ..] = &*entry else {
                continue;
            };
            // A small letter is of a file that git is told to assume unchanged. An `S` is of one that it is
            // told is not here, as it is in a checkout of a part of the repository.
            let is_here = || {
                let file = top.join(OsStr::from_bytes(name));
                file.symlink_metadata().is_ok()
            };
            if letter.is_ascii_lowercase() || (*letter == b'S' && is_here()) {
                overlooked.marked.push(in_words(name));
            }
        }
        for name in listed(top, "ls-files", &["ls-files", "-z", "--", ":(attr:ident)"])? {
            let file = top.join(OsStr::from_bytes(&name));
            // Git tells of a file that is gone or is a link now.
            if !file.symlink_metadata().is_ok_and(|found| found.is_file()) {
                continue;
            }
            let text = read(&file)?;
            let notes = notes_of(&text);
            // Git leaves the id of another version control system as it was committed.
            if !notes.is_empty() && notes != notes_of(&committed(top, commit, &name)?) {
                overlooked.annotated.push(in_words(&name));
            }
        }
        Ok(overlooked)
    }

    /// Why nobody can say that the tree holds what the commit does; none when git can.
    pub(super) fn why(&self) -> Option<String> {
        if !self.marked.is_empty() {
            return Some(format!(
                "git is told not to look for changes of {}; undo that with git update-index \
                 --no-assume-unchanged and --no-skip-worktree, and take back with git checkout what git \
                 status names then",
                the_first(&self.marked, ", ")
            ));
        }
        (!self.annotated.is_empty()).then(|| {
            format!(
                "git does not look at what stands in $Id: …$, and that is not its own id in {}; delete the \
                 files and check them out again",
                the_first(&self.annotated, ", ")
            )
        })
    }
}

fn read(file: &Path) -> Result<Vec<u8>, TreeError> {
    fs::read(file).map_err(|error| {
        let why = format!("a file of the work could not be read: {error}");
        io::Error::new(error.kind(), why).into()
    })
}

/// The file `name` as the `commit` itself has it; empty when it has none.
fn committed(top: &Path, commit: &CommitSha, name: &[u8]) -> io::Result<Vec<u8>> {
    let mut place = OsString::from(format!("{commit}:"));
    place.push(OsStr::from_bytes(name));
    let found = git_command(top)
        .args(["cat-file", "blob"])
        .arg(place)
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .stdin(Stdio::null())
        .output()?;
    Ok(if found.status.success() {
        found.stdout
    } else {
        Vec::new()
    })
}

/// What stands in the places `$Id: …$` of this `text` and is no id of git.
fn notes_of(text: &[u8]) -> Vec<&[u8]> {
    let mut notes = Vec::new();
    for line in text.split(|byte| *byte == b'\n') {
        let mut parts = line.split(|byte| *byte == b'$').skip(1).peekable();
        while let Some(part) = parts.next() {
            let said = part.strip_prefix(b"Id:").filter(|said| !is_id(said));
            if parts.peek().is_some() {
                notes.extend(said);
            }
        }
    }
    notes
}

fn is_id(said: &[u8]) -> bool {
    let id = said
        .strip_prefix(b" ")
        .and_then(|said| said.strip_suffix(b" "));
    id.is_some_and(|id| IDS.contains(&id.len()) && id.iter().all(u8::is_ascii_hexdigit))
}
