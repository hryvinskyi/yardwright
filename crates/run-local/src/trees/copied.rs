//! Files that git does not keep, copied from the checkout into a tree that is made ready.
//!
//! An agent wrote the branch of the tree, and anything can stand in the checkout. So no link is
//! followed in either, and what git would take into a commit is not copied.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File, Metadata, Permissions};
use std::io;
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use nix::errno::Errno;
use nix::fcntl::{AtFlags, OFlag, openat, renameat};
use nix::sys::stat::{Mode, SFlag, fstat, fstatat, mkdirat};
use nix::unistd::{UnlinkatFlags, unlinkat};
use thiserror::Error;

use yw_domain::run::copied::{CopiedPath, CopiedPaths, is_gits_own};
use yw_domain::run::story::plain_line;

use super::cleared::standing_at;
use super::found_before::{Note, composed};
use super::{TreeError, Trees, git, git_command};
use crate::supervise::{CaptureError, capture_into};

const MIB: u64 = 1024 * 1024;

/// The most a tree gets.
const LIMITS: Limits = Limits {
    files: 1000,
    bytes: 64 * MIB,
};

/// What a file is called in its folder while it is written.
pub(super) const UNFINISHED: &str = ".yw-copying";

/// How long git may take for one answer, when the run has longer.
const PATIENCE: Duration = Duration::from_secs(120);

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
    /// the others. What stands in the tree and git does not track is noted first, unless something that is
    /// no note stands at the note's name: [`Self::clear_copied`] leaves what the note names and git still
    /// ignores.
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
            Note::take(tree, &copying)?;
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

/// One copying from a checkout into a tree.
pub(super) struct Copying<'a> {
    checkout: &'a Path,
    tree: &'a Path,
    began: Instant,
    time: Duration,
    stop: &'a AtomicBool,
}

impl<'a> Copying<'a> {
    pub(super) fn new(
        checkout: &'a Path,
        tree: &'a Path,
        time: Duration,
        stop: &'a AtomicBool,
    ) -> Self {
        Self {
            checkout,
            tree,
            began: Instant::now(),
            time,
            stop,
        }
    }

    /// The time that is left.
    fn goes_on(&self) -> Result<Duration, CopyError> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(CopyError::Stopped);
        }
        let left = self.time.saturating_sub(self.began.elapsed());
        if left.is_zero() {
            return Err(CopyError::OutOfTime);
        }
        Ok(left)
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
            self.goes_on()?;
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
        let index = self.index()?;
        let mut placed = Vec::new();
        for (path, mode) in files {
            let place = place_in(self.tree, &path)
                .and_then(|place| index.forbids(&place).map_or(Ok(place), Err));
            match place {
                Ok(place) => placed.push((path, mode, place)),
                Err(why) => refused.push(NotCopied { path, why }),
            }
        }
        let ignored = self.ignored(placed.iter().map(|(_, _, place)| place))?;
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

    /// What the index of the tree names.
    fn index(&self) -> Result<Index<'a>, CopyError> {
        let mut command = git_command(self.tree);
        command.args(["ls-files", "--stage", "-z"]);
        let answer = self.asked(command, None)?;
        let answer = answer.filter(|answer| answer.status.success());
        let answer = answer.ok_or(CopyError::Unanswered)?;
        Ok(Index::read(self.tree, &answer.stdout))
    }

    /// Those of `files` that the rules of git ignore in the tree.
    fn ignored<'p>(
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
        let left = self.goes_on()?;
        let deadline = Instant::now() + left.min(PATIENCE);
        let mut stdout = Vec::new();
        let take = |piece: &[u8]| {
            stdout.extend_from_slice(piece);
            Ok(())
        };
        match capture_into(command, input, deadline, self.stop, take) {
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

    /// Writes `files` into the tree. Answers those that could not be read or written.
    pub(super) fn put_all(
        &self,
        files: &BTreeMap<PathBuf, u32>,
    ) -> Result<Vec<NotCopied>, CopyError> {
        let mut refused = Vec::new();
        for (path, mode) in files {
            self.goes_on()?;
            if let Err(why) = self.put(path, *mode) {
                refused.push(NotCopied {
                    path: path.clone(),
                    why,
                });
            }
        }
        Ok(refused)
    }

    /// Copies the file at `path`, with those of the rights in `mode` that a copy of it may have now.
    fn put(&self, path: &Path, mode: u32) -> Result<(), Why> {
        let name = path.file_name().ok_or(Why::Absent)?;
        let Source {
            mut file,
            rights,
            folders,
        } = Source::open(self.checkout, path)?;
        let folder = self.folder_in_tree(&folders)?;
        // Whoever may not read the file in the checkout may not read a part of its copy either.
        let flags =
            OFlag::O_WRONLY | OFlag::O_CREAT | OFlag::O_EXCL | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC;
        let mut copy = openat(&folder, UNFINISHED, flags, Mode::S_IRUSR | Mode::S_IWUSR)
            .map(File::from)
            .map_err(|error| Why::Unwritten(error.into()))?;
        let written = io::copy(&mut file, &mut copy)
            .and_then(|_| copy.set_permissions(Permissions::from_mode(mode & rights)))
            .and_then(|()| Ok(renameat(&folder, UNFINISHED, &folder, name)?));
        written.map_err(|error| {
            if let Err(error) = unlinkat(&folder, UNFINISHED, UnlinkatFlags::NoRemoveDir) {
                tracing::debug!(%error, "a part of a copied file could not be deleted");
            }
            Why::Unwritten(error)
        })
    }

    /// Opens the folder of the tree that the last of `folders` leads to, each in the one before it, and
    /// makes those that the tree lacks, with the rights that are given. One that the tree has stays as it
    /// is, open as it may be: git made it for the files of the branch.
    fn folder_in_tree(&self, folders: &[(OsString, Mode)]) -> Result<File, Why> {
        let mut folder = File::open(self.tree).map_err(Why::Unwritten)?;
        let mut at = PathBuf::new();
        for (part, rights) in folders {
            at.push(part);
            match mkdirat(&folder, part.as_os_str(), *rights | Mode::S_IRWXU) {
                Ok(()) | Err(Errno::EEXIST) => {}
                Err(error) => return Err(Why::Unwritten(error.into())),
            }
            folder = match open_in(&folder, part, OFlag::O_DIRECTORY) {
                Ok(opened) => opened,
                Err(_) if kind_in(&folder, part) == Some(SFlag::S_IFLNK) => {
                    return Err(Why::LinkInTree(at));
                }
                Err(error) => return Err(Why::Unwritten(error.into())),
            };
        }
        Ok(folder)
    }
}

/// The `path` with each name in it composed. Two paths that a disk may take for one because it does not tell
/// the forms of a letter apart are the same then; whether it does take them for one, only the disk says.
fn as_compared(path: &Path) -> PathBuf {
    let path = composed(path.as_os_str().as_bytes());
    OsString::from_vec(path.into_owned()).into()
}

/// How git begins the line of a submodule when it lists an index.
const SUBMODULE: &[u8] = b"160000 ";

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

/// Whom the folders on a way in the checkout let through, besides their owner.
struct LetThrough {
    group: bool,
    others: bool,
}

impl LetThrough {
    /// Takes the way on through a folder with these rights.
    fn narrow(&mut self, folder: Mode) {
        self.group &= folder.contains(Mode::S_IXGRP);
        self.others &= folder.contains(Mode::S_IXOTH);
    }

    /// What is left of the rights of a folder at the end of the way.
    fn of_folder(&self, rights: Mode) -> Mode {
        let mut withheld = Mode::empty();
        withheld.set(Mode::S_IRWXG, !self.group);
        withheld.set(Mode::S_IRWXO, !self.others);
        rights - withheld
    }

    /// What is left of the rights of a file at the end of the way.
    fn of_file(&self, rights: u32) -> u32 {
        let group = if self.group { 0o070 } else { 0 };
        let others = if self.others { 0o007 } else { 0 };
        rights & (0o700 | group | others)
    }
}

/// A file of the checkout, open to be read.
struct Source {
    file: File,
    /// The rights that a copy of it may have: those it had when it was opened, less what the folders on
    /// the way to it withhold.
    rights: u32,
    /// The names of the folders on the way to it, from the top one, with the rights that a copy of each
    /// may have.
    folders: Vec<(OsString, Mode)>,
}

impl Source {
    /// Opens the file at `path` part by part, each in the folder that was opened before it: whatever
    /// takes the place of a part meanwhile, no link leads elsewhere.
    fn open(checkout: &Path, path: &Path) -> Result<Self, Why> {
        let mut folder = File::open(checkout).map_err(Why::Unread)?;
        let mut way = LetThrough {
            group: true,
            others: true,
        };
        way.narrow(rights_of(&folder)?);
        let mut folders = Vec::new();
        let mut at = PathBuf::new();
        for part in path.parent().into_iter().flatten() {
            at.push(part);
            folder = open_in(&folder, part, OFlag::O_DIRECTORY)
                .map_err(|error| why_not_opened(&folder, part, at.clone(), error))?;
            let rights = rights_of(&folder)?;
            folders.push((part.to_owned(), way.of_folder(rights)));
            way.narrow(rights);
        }
        let name = path.file_name().ok_or(Why::Absent)?;
        // Without O_NONBLOCK the opening of a pipe waits for somebody who writes into it.
        let file = open_in(&folder, name, OFlag::O_NONBLOCK)
            .map_err(|error| why_not_opened(&folder, name, path.to_owned(), error))?;
        let standing = file.metadata().map_err(Why::Unread)?;
        if standing.is_dir() {
            Err(Why::Unread(io::ErrorKind::IsADirectory.into()))
        } else if standing.is_file() {
            Ok(Self {
                file,
                rights: way.of_file(standing.permissions().mode()),
                folders,
            })
        } else {
            Err(Why::NeitherFileNorFolder)
        }
    }
}

/// The rights of the open `folder`.
fn rights_of(folder: &File) -> Result<Mode, Why> {
    let standing = fstat(folder).map_err(|error| Why::Unread(error.into()))?;
    let everybodys = Mode::S_IRWXU | Mode::S_IRWXG | Mode::S_IRWXO;
    Ok(Mode::from_bits_truncate(standing.st_mode) & everybodys)
}

/// Opens `part` of the open `folder` for reading, unless it is a link.
fn open_in(folder: &File, part: &OsStr, kind: OFlag) -> nix::Result<File> {
    let flags = OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC | kind;
    openat(folder, part, flags, Mode::empty()).map(File::from)
}

/// What kind of thing `part` of the open `folder` is; none when that cannot be seen. Systems differ in the
/// error they give for a link that is not to be followed, so this tells one.
fn kind_in(folder: &File, part: &OsStr) -> Option<SFlag> {
    let standing = fstatat(folder, part, AtFlags::AT_SYMLINK_NOFOLLOW).ok()?;
    Some(SFlag::from_bits_truncate(standing.st_mode) & SFlag::S_IFMT)
}

/// Why `part` of the open `folder`, which is `at` in the checkout, could not be opened.
fn why_not_opened(folder: &File, part: &OsStr, at: PathBuf, error: Errno) -> Why {
    match kind_in(folder, part) {
        Some(SFlag::S_IFLNK) => Why::Link(at),
        Some(SFlag::S_IFREG | SFlag::S_IFDIR) | None => Why::Unread(error.into()),
        Some(_) => Why::NeitherFileNorFolder,
    }
}

/// What stands at `path` in the checkout, with no link on the way there.
fn standing_in(checkout: &Path, path: &CopiedPath) -> Result<Metadata, Why> {
    let mut at = PathBuf::new();
    let mut found = Err(Why::Absent);
    for part in path.parts() {
        at.push(part);
        let standing =
            fs::symlink_metadata(checkout.join(&at)).map_err(|error| match error.kind() {
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Why::Absent,
                _ => Why::Unread(error),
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
