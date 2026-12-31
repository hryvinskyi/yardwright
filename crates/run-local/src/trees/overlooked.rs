//! Files that may be otherwise than the commit has them while git says that nothing is changed.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::process::Stdio;

use yw_domain::commit::CommitSha;

use super::TreeError;
use super::copied::the_first;
use super::git::git_as_committed;
use super::kept_out::{entries, fed, in_words, listed};

/// The lengths of an id of git, in hexadecimal digits.
const IDS: [usize; 2] = [40, 64];

/// How many files of a commit are held in memory at once.
const AT_ONCE: usize = 200;

/// What stands in the places `$Id: …$` of a file and is no id of git.
type Notes = Vec<Vec<u8>>;

/// A file of a commit.
struct Committed {
    name: Vec<u8>,
    /// What git calls what is in it.
    id: Vec<u8>,
}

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
        Ok(Self {
            marked: marked(top)?,
            annotated: annotated(top, commit)?,
        })
    }

    /// Why nobody can say that the tree holds what the commit does; none when git can.
    pub(super) fn why(&self) -> Option<String> {
        if !self.marked.is_empty() {
            return Some(format!(
                "git is told not to look for changes of {}; undo that with git update-index \
                 --no-assume-unchanged and --no-skip-worktree, and see with git status what is not as the \
                 commit has it",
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

fn marked(top: &Path) -> Result<Vec<String>, TreeError> {
    let mut marked = Vec::new();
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
            marked.push(in_words(name));
        }
    }
    Ok(marked)
}

fn annotated(top: &Path, commit: &CommitSha) -> Result<Vec<String>, TreeError> {
    let mut noted = BTreeMap::new();
    for name in listed(top, "ls-files", &["ls-files", "-z", "--", ":(attr:ident)"])? {
        let file = top.join(OsStr::from_bytes(&name));
        // Git tells of a file that is gone or is a link now.
        if !file.symlink_metadata().is_ok_and(|found| found.is_file()) {
            continue;
        }
        let notes = notes_of(&read(&file)?);
        if !notes.is_empty() {
            noted.insert(name, notes);
        }
    }
    if noted.is_empty() {
        return Ok(Vec::new());
    }
    // Git leaves the id of another version control system as it was committed.
    let files = files_of(top, commit, |name| noted.contains_key(name))?;
    for some in files.chunks(AT_ONCE) {
        for (file, notes) in some.iter().zip(&committed_notes(top, some)?) {
            if noted.get(&file.name) == Some(notes) {
                noted.remove(&file.name);
            }
        }
    }
    Ok(noted.keys().map(|name| in_words(name)).collect())
}

fn read(file: &Path) -> Result<Vec<u8>, TreeError> {
    fs::read(file).map_err(|error| {
        let why = format!("a file of the work could not be read: {error}");
        io::Error::new(error.kind(), why).into()
    })
}

/// The files of `commit` whose names are `wanted`.
fn files_of(
    top: &Path,
    commit: &CommitSha,
    wanted: impl Fn(&[u8]) -> bool,
) -> Result<Vec<Committed>, TreeError> {
    let list = git_as_committed(top)
        .args(["ls-tree", "-r", "-z", "--full-tree", commit.as_str()])
        .stdin(Stdio::null())
        .output()?;
    let files = entries("ls-tree", list)?;
    let files = files.iter().filter_map(|entry| {
        let mut parts = entry.splitn(2, |byte| *byte == b'\t');
        let id = parts.next()?.rsplit(|byte| *byte == b' ').next()?;
        let name = parts.next().filter(|name| wanted(name))?;
        Some(Committed {
            name: name.to_vec(),
            id: id.to_vec(),
        })
    });
    Ok(files.collect())
}

/// The notes that each of these `files` has as it was committed, in their order.
fn committed_notes(top: &Path, files: &[Committed]) -> Result<Vec<Notes>, TreeError> {
    let ids: Vec<_> = files.iter().map(|file| &*file.id).collect();
    let printed = fed(
        git_as_committed(top).args(["cat-file", "--batch"]),
        "cat-file",
        &ids.join(&b'\n'),
    )?;
    let unreadable = TreeError::Unreadable("what is in the files of the commit");
    notes_in_each(&printed).ok_or(unreadable)
}

/// The notes in each object that git `printed` one after another; none in one that the repository lacks.
fn notes_in_each(mut printed: &[u8]) -> Option<Vec<Notes>> {
    let mut each = Vec::new();
    while !printed.is_empty() {
        let end = printed.iter().position(|byte| *byte == b'\n')?;
        let (about, rest) = printed.split_at(end);
        let about = str::from_utf8(about).ok()?;
        let rest = rest.get(1..)?;
        if about.ends_with(" missing") {
            each.push(Vec::new());
            printed = rest;
            continue;
        }
        let size = about.rsplit(' ').next()?.parse::<usize>().ok()?;
        each.push(notes_of(rest.get(..size)?));
        // A line end stands after what is in it.
        printed = rest.get(size + 1..)?;
    }
    Some(each)
}

/// The notes in this `text`.
fn notes_of(text: &[u8]) -> Notes {
    let mut notes = Vec::new();
    for line in text.split(|byte| *byte == b'\n') {
        let mut parts = line.split(|byte| *byte == b'$').skip(1).peekable();
        while let Some(part) = parts.next() {
            let said = part.strip_prefix(b"Id:").filter(|said| !is_id(said));
            if parts.peek().is_some() {
                notes.extend(said.map(<[u8]>::to_vec));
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
