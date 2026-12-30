//! What git tracks and ignores in a tree, as a copying into the tree asks it.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use super::cleared::standing_at;
use super::copied::{CopyError, TimeGiven, Why};
use super::found_before::composed;
use super::git::git_command;
use crate::supervise::{CaptureError, capture_into};

/// How long git may take for one answer, when the run has longer.
const PATIENCE: Duration = Duration::from_secs(120);

/// Git, asked about `tree` within the time of a copying.
pub(super) struct Asking<'a> {
    pub(super) tree: &'a Path,
    pub(super) time: TimeGiven<'a>,
}

impl<'a> Asking<'a> {
    /// What the index of the tree names.
    pub(super) fn index(&self) -> Result<Index<'a>, CopyError> {
        let mut command = git_command(self.tree);
        command.args(["ls-files", "--stage", "-z"]);
        let answer = self.asked(command, None)?;
        let answer = answer.filter(|answer| answer.status.success());
        let answer = answer.ok_or(CopyError::Unanswered)?;
        Ok(Index::read(self.tree, &answer.stdout))
    }

    /// Those of `files` that the rules of git ignore in the tree.
    pub(super) fn ignored<'p>(
        &self,
        files: impl Iterator<Item = &'p PathBuf>,
    ) -> Result<BTreeSet<Vec<u8>>, CopyError> {
        let files = files.map(|file| file.as_os_str().as_bytes());
        // On macOS git may compose the names that it reads from the disk, in a way of its own, and holds its
        // rules against those. It does the same to an argument, but not to what it is given to read.
        let (as_arguments, to_read): (Vec<&[u8]>, Vec<&[u8]>) =
            files.partition(|file| cfg!(target_os = "macos") && !file.is_ascii());
        let mut ignored = BTreeSet::new();
        if !to_read.is_empty() {
            let (_, said) = self.check_ignore(&["-z", "--stdin"], Some(&to_read.join(&0)))?;
            ignored.extend(said.split(|byte| *byte == 0).map(<[u8]>::to_vec));
        }
        for file in as_arguments {
            let ask = ["--quiet".as_ref(), "--".as_ref(), OsStr::from_bytes(file)];
            let (is_ignored, _) = self.check_ignore(&ask, None)?;
            if is_ignored {
                ignored.insert(file.to_vec());
            }
        }
        Ok(ignored)
    }

    /// Whether the rules of git ignore anything that it is asked about, and what it says.
    fn check_ignore(
        &self,
        ask: &[impl AsRef<OsStr>],
        input: Option<&[u8]>,
    ) -> Result<(bool, Vec<u8>), CopyError> {
        let mut command = git_command(self.tree);
        // With the index, git takes each path for a pattern of the files it tracks, and gives no answer
        // at all when one lies in a submodule.
        command.args(["check-ignore", "--no-index"]).args(ask);
        let answer = self.asked(command, input)?;
        let answer = answer.ok_or(CopyError::Unanswered)?;
        match answer.status.code() {
            Some(0) => Ok((true, answer.stdout)),
            Some(1) => Ok((false, answer.stdout)),
            _ => Err(CopyError::Unanswered),
        }
    }

    /// What came of `command`, which is given `input` to read; none when it gave no answer.
    pub(super) fn asked(
        &self,
        command: Command,
        input: Option<&[u8]>,
    ) -> Result<Option<Output>, CopyError> {
        let left = self.time.goes_on()?;
        let deadline = Instant::now() + left.min(PATIENCE);
        let mut stdout = Vec::new();
        let take = |piece: &[u8]| {
            stdout.extend_from_slice(piece);
            Ok(())
        };
        match capture_into(command, input, deadline, self.time.stop, take) {
            Ok((status, stderr)) => Ok(Some(Output {
                status,
                stdout,
                stderr,
            })),
            Err(failure) => match failure.error {
                CaptureError::Stopped => Err(CopyError::Stopped),
                CaptureError::OutOfTime if left <= PATIENCE => Err(CopyError::OutOfTime),
                CaptureError::OutOfTime | CaptureError::Io(_) | CaptureError::TooLarge => Ok(None),
            },
        }
    }
}

/// The `path` with each name in it composed. Two paths that a disk may take for one because it does not tell
/// the forms of a letter apart are the same then; whether it does take them for one, only the disk says.
fn as_compared(path: &Path) -> PathBuf {
    let path = composed(path.as_os_str().as_bytes());
    OsString::from_vec(path.into_owned()).into()
}

/// How git begins the line of a submodule when it lists an index.
pub(super) const SUBMODULE: &[u8] = b"160000 ";

/// What the index of `tree` names.
pub(super) struct Index<'a> {
    tree: &'a Path,
    /// All of it, by the paths as they are compared.
    entries: BTreeMap<PathBuf, Vec<Entry>>,
}

struct Entry {
    /// The path as git has it.
    path: PathBuf,
    is_submodule: bool,
}

impl<'a> Index<'a> {
    /// Reads what `git ls-files --stage -z` listed.
    pub(super) fn read(tree: &'a Path, listed: &[u8]) -> Self {
        let mut entries: BTreeMap<PathBuf, Vec<Entry>> = BTreeMap::new();
        for line in listed.split(|byte| *byte == 0) {
            let Some(path) = line.splitn(2, |byte| *byte == b'\t').nth(1) else {
                continue;
            };
            let path = Path::new(OsStr::from_bytes(path));
            entries.entry(as_compared(path)).or_default().push(Entry {
                path: path.to_owned(),
                is_submodule: line.starts_with(SUBMODULE),
            });
        }
        Self { tree, entries }
    }

    /// Why no file is copied to `place`; none when the index has nothing against it.
    pub(super) fn forbids(&self, place: &Path) -> Option<Why> {
        if self.at(place).next().is_some() {
            return Some(Why::Tracked);
        }
        let mut folders = place.ancestors().skip(1);
        let submodule =
            folders.find_map(|folder| self.at(folder).find(|entry| entry.is_submodule))?;
        Some(Why::InSubmodule(submodule.path.clone()))
    }

    /// The entries that stand at `place`, whatever form of its name git has.
    fn at(&self, place: &Path) -> impl Iterator<Item = &Entry> {
        let alike = self.entries.get(&as_compared(place));
        let alike = alike.into_iter().flatten();
        alike.filter(move |entry| self.are_one(&entry.path, place))
    }

    /// Whether the path that git has and `place`, which are the same as they are compared, are one file or
    /// folder. The disk says so, and neither the system nor a setting of git can: a system that composes no
    /// name may have the folder of one that does. Where the disk cannot say it, they count as one, so that
    /// nothing git tracks is written over.
    fn are_one(&self, gits: &Path, place: &Path) -> bool {
        if gits == place {
            return true;
        }
        let standing = |path: &Path| standing_at(&self.tree.join(path));
        match (standing(gits), standing(place)) {
            (Ok(Some(gits)), Ok(Some(place))) => {
                (gits.dev(), gits.ino()) == (place.dev(), place.ino())
            }
            (Ok(Some(_)), Ok(None)) => false,
            (Ok(None) | Err(_), _) | (_, Err(_)) => true,
        }
    }
}
