//! Files that may be otherwise than the commit has them while git says that nothing is changed.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

use super::TreeError;
use super::copied::the_first;
use super::kept_out::{in_words, listed};

/// The lengths of an id of git, in hexadecimal digits.
const IDS: [usize; 2] = [40, 64];

/// Such files of a tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Overlooked {
    /// Those that git is told not to look at.
    marked: Vec<String>,
    /// Those with the attribute `ident` in which a `$Id: …$` holds something else than an id. Git compares
    /// such a place as `$Id$`, whatever stands in it.
    annotated: Vec<String>,
}

impl Overlooked {
    /// Those in the tree whose top is `top`.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot name the files, or one cannot be read.
    pub(super) fn of(top: &Path) -> Result<Self, TreeError> {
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
            if file.symlink_metadata().is_ok_and(|found| found.is_file())
                && is_annotated(&read(&file)?)
            {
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
                 --no-assume-unchanged and --no-skip-worktree",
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

/// Whether a `$Id: …$` in this `text` holds something else than an id of git.
fn is_annotated(text: &[u8]) -> bool {
    text.split(|byte| *byte == b'\n').any(|line| {
        let mut parts = line.split(|byte| *byte == b'$').skip(1).peekable();
        while let Some(part) = parts.next() {
            let is_closed = parts.peek().is_some();
            if is_closed && part.strip_prefix(b"Id:").is_some_and(|said| !is_id(said)) {
                return true;
            }
        }
        false
    })
}

fn is_id(said: &[u8]) -> bool {
    let id = said
        .strip_prefix(b" ")
        .and_then(|said| said.strip_suffix(b" "));
    id.is_some_and(|id| IDS.contains(&id.len()) && id.iter().all(u8::is_ascii_hexdigit))
}
