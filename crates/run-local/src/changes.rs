//! What a run's branch changes against the commit its work goes from, file by file, as git says it.

use std::path::Path;
use std::process::ExitStatus;
use std::time::{Duration, Instant};

use yw_domain::commit::CommitSha;
use yw_domain::run::changes::{ChangeKind, ChangedFile, ChangedPath, FilePatch, RunChanges};

use crate::supervise::{CaptureError, CaptureFailure, NEVER, capture, capture_into};
use crate::trees::{TreeError, git_command};

/// How long git may take to say what changed.
const PATIENCE: Duration = Duration::from_secs(60);

/// The most lines kept of all files, in bytes: more than are told at once.
const MOST_LINES: usize = 8 * 1024 * 1024;

/// What git is told before its command, so that the settings of a person change nothing in what it
/// says.
const PLAINLY: [&str; 6] = [
    "-c",
    "diff.relative=false",
    "-c",
    "diff.suppressBlankEmpty=false",
    "-c",
    "core.attributesFile=/dev/null",
];

/// How every reading of a change begins, for the same reason.
const DIFF: [&str; 12] = [
    "diff",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--submodule=short",
    "--ignore-submodules=none",
    "--find-renames",
    "-l1000",
    "-O/dev/null",
    "--diff-algorithm=default",
    "--indent-heuristic",
    "--inter-hunk-context=0",
];

/// What the work in the repository of `checkout` changes from `base` to `head`. The lines of a file
/// that are too many to be told are left out.
///
/// # Errors
/// [`TreeError`] when git cannot say, or says it in another way than it does today.
pub fn changes(
    checkout: &Path,
    base: &CommitSha,
    head: &CommitSha,
) -> Result<RunChanges, TreeError> {
    let read = |how: &[&str]| {
        let mut command = git_command(checkout);
        command
            .env("GIT_ATTR_NOSYSTEM", "1")
            .args(PLAINLY)
            .args(DIFF)
            .args(how)
            .args([base.as_str(), head.as_str()]);
        (command, Instant::now() + PATIENCE)
    };
    let (command, deadline) = read(&["--raw", "--numstat", "-z"]);
    let named = capture(command, None, deadline, &NEVER).map_err(unread)?;
    well(DIFF[0], named.status, &named.stderr)?;

    let mut shown = Shown::default();
    let take = |bytes: &[u8]| {
        shown.read(bytes);
        Ok(())
    };
    let (command, deadline) = read(&["--patch", "--unified=3"]);
    let (status, said) = capture_into(command, None, deadline, &NEVER, take).map_err(unread)?;
    well(DIFF[0], status, &said)?;

    let files = files(&named.stdout, shown.files()).ok_or(UNREADABLE)?;
    Ok(RunChanges::of(base.clone(), head.clone(), files))
}

/// What a plumbing command of git prints about the repository of `checkout`.
pub(crate) fn printed(
    checkout: &Path,
    command: &str,
    arguments: &[&str],
) -> Result<Vec<u8>, TreeError> {
    let mut git = git_command(checkout);
    git.arg(command).args(arguments);
    let answer = capture(git, None, Instant::now() + PATIENCE, &NEVER).map_err(unread)?;
    well(command, answer.status, &answer.stderr)?;
    Ok(answer.stdout)
}

const UNREADABLE: TreeError = TreeError::Unreadable("what the run changed");

fn unread(failure: CaptureFailure) -> TreeError {
    match failure.error {
        CaptureError::Io(error) => TreeError::NotRun(error),
        CaptureError::TooLarge | CaptureError::OutOfTime | CaptureError::Stopped => UNREADABLE,
    }
}

fn well(command: &str, status: ExitStatus, said: &[u8]) -> Result<(), TreeError> {
    if status.success() {
        return Ok(());
    }
    Err(TreeError::Refused {
        command: command.to_owned(),
        said: String::from_utf8_lossy(said).trim().to_owned(),
    })
}

/// The files `named` lists, first by what became of each and then, in the same order, by its numbers
/// of lines. `shown` has the lines in that order too.
fn files(named: &[u8], shown: Vec<Option<Vec<u8>>>) -> Option<Vec<ChangedFile>> {
    let mut words = named
        .split(|byte| *byte == 0)
        .filter(|word| !word.is_empty());
    let mut became = Vec::new();
    let mut counted = None;
    while let Some(word) = words.next() {
        if word[0] != b':' {
            counted = Some(word);
            break;
        }
        // The rights and the contents before and after, and a letter for what became of the file.
        let letter = *word.rsplit(|byte| *byte == b' ').next()?.first()?;
        let moved = matches!(letter, b'R' | b'C');
        let first = path(words.next()?)?;
        let second = if moved {
            Some(path(words.next()?)?)
        } else {
            None
        };
        became.push((letter, first, second));
    }
    let mut shown = shown.into_iter();
    let mut files = Vec::with_capacity(became.len());
    for (letter, first, second) in became {
        let numbers = match counted.take() {
            Some(word) => word,
            None => words.next()?,
        };
        let mut fields = numbers.splitn(3, |byte| *byte == b'\t');
        let (added, removed) = (fields.next()?, fields.next()?);
        if fields.next()?.is_empty() {
            // A moved file is named after its numbers, by both its paths.
            words.next()?;
            words.next()?;
        }
        let mut lines = shown.next()?;
        if letter == b'T' {
            // A file that became another kind of file is shown as one gone and one new.
            let new = shown.next()?;
            lines = lines.zip(new).map(|(gone, new)| [gone, new].concat());
        }
        let patch = match lines {
            _ if added == b"-" => FilePatch::Binary,
            None => FilePatch::LeftOut,
            Some(lines) => FilePatch::Text(String::from_utf8_lossy(&lines).into_owned()),
        };
        let (path, from) = match second {
            Some(now) => (now, (letter == b'R').then_some(first)),
            None => (first, None),
        };
        files.push(ChangedFile {
            path,
            from,
            kind: match letter {
                b'A' | b'C' => ChangeKind::Added,
                b'D' => ChangeKind::Deleted,
                _ => ChangeKind::Changed,
            },
            added: number(added),
            removed: number(removed),
            patch,
        });
    }
    Some(files)
}

fn path(word: &[u8]) -> Option<ChangedPath> {
    ChangedPath::parse(&String::from_utf8_lossy(word)).ok()
}

/// How many lines, none of a file that holds no text.
fn number(word: &[u8]) -> u32 {
    let digits = std::str::from_utf8(word).unwrap_or_default();
    digits.parse().unwrap_or(0)
}

/// What git shows of the files, read piece by piece. Every line of a file has a mark before it, so a
/// line that begins with git's own words begins the next file.
#[derive(Default)]
struct Shown {
    files: Vec<ShownFile>,
    /// How many bytes of lines are kept.
    kept: usize,
    /// The line that is not read to its end.
    line: Vec<u8>,
}

/// What is shown of one file.
struct ShownFile {
    /// Its lines, from the first of git's `@@` on; `None` when they are too many to be told.
    lines: Option<Vec<u8>>,
    /// Whether that `@@` was read.
    begun: bool,
}

impl Shown {
    fn read(&mut self, bytes: &[u8]) {
        for piece in bytes.split_inclusive(|byte| *byte == b'\n') {
            // A line too long for its file is not needed whole: its file is left out.
            let room = (RunChanges::MAX_FILE_BYTES + 1).saturating_sub(self.line.len());
            self.line.extend_from_slice(&piece[..piece.len().min(room)]);
            if piece.ends_with(b"\n") {
                self.end_line();
            }
        }
    }

    fn end_line(&mut self) {
        if self.line.starts_with(b"diff --git ") {
            self.files.push(ShownFile {
                lines: Some(Vec::new()),
                begun: false,
            });
        } else if let Some(file) = self.files.last_mut() {
            file.begun |= self.line.starts_with(b"@@");
            if let Some(lines) = file.lines.as_mut().filter(|_| file.begun) {
                let is_told = lines.len() + self.line.len() <= RunChanges::MAX_FILE_BYTES
                    && self.kept + self.line.len() <= MOST_LINES;
                if is_told {
                    self.kept += self.line.len();
                    lines.extend_from_slice(&self.line);
                } else {
                    self.kept -= lines.len();
                    file.lines = None;
                }
            }
        }
        self.line.clear();
    }

    /// The lines of each file.
    fn files(self) -> Vec<Option<Vec<u8>>> {
        self.files.into_iter().map(|file| file.lines).collect()
    }
}
