//! One file of the checkout, put into a tree through the handles of the folders that lead to it in both,
//! with the permissions that it may have there.

use std::ffi::{OsStr, OsString};
use std::fs::{File, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use nix::errno::Errno;
use nix::fcntl::{AtFlags, OFlag, openat, renameat};
use nix::sys::stat::{Mode, SFlag, fstat, fstatat, mkdirat};
use nix::unistd::{UnlinkatFlags, unlinkat};

use super::copied::Why;

/// What a file is called in its folder while it is written.
pub(super) const UNFINISHED: &str = ".yw-copying";

/// The checkout that files are taken from, and the tree that they are put into.
pub(super) struct Placing<'a> {
    pub(super) checkout: &'a Path,
    pub(super) tree: &'a Path,
}

impl Placing<'_> {
    /// Copies the file at `path`, with those of the rights in `mode` that a copy of it may have now.
    pub(super) fn put(&self, path: &Path, mode: u32) -> Result<(), Why> {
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

/// Opens the file at `path` of the folder `top` to be read; none when it is no ordinary file, or when a link
/// is on the way to it.
pub(crate) fn opened_in(top: &Path, path: &Path) -> io::Result<Option<File>> {
    match Source::open(top, path) {
        Ok(source) => Ok(Some(source.file)),
        Err(Why::Unread(error) | Why::Unwritten(error)) => Err(error),
        Err(
            Why::Absent
            | Why::Link(_)
            | Why::NeitherFileNorFolder
            | Why::GitsOwn
            | Why::NotIgnored
            | Why::Tracked
            | Why::InSubmodule(_)
            | Why::LinkInTree(_)
            | Why::NoFolderInTree(_)
            | Why::NoFileInTree,
        ) => Ok(None),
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
