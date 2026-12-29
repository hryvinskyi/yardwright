//! Reading files that this user's other programs may change, exchange or make endless at any moment.

use std::ffi::OsString;
use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use nix::errno::Errno;
use nix::fcntl::{AT_FDCWD, AtFlags, OFlag};
use nix::unistd::{AccessFlags, Uid, faccessat};
use sha2::{Digest as _, Sha256};

use yw_secret::model::{AbsolutePath, Digest};
use yw_secret::ports::FileProblem;

/// Where a program is looked for that is asked for by its name, and the `PATH` every program is
/// started with. It is a constant: whoever starts this process chooses its environment.
pub(crate) const SEARCH_PATH: &str =
    "/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin";

/// The most that is read of all files of one use together: 1 GiB. Without an end to it, one request
/// could keep a thread reading for ever.
pub(crate) const MOST_BYTES: u64 = 1 << 30;

/// What stands for the process that looks: a path below one of these leads the program that is given
/// it to a descriptor of its own, and this process to one of this process.
const OF_THE_ONE_WHO_LOOKS: [&str; 5] = [
    "/dev/fd",
    "/dev/stdin",
    "/dev/stdout",
    "/dev/stderr",
    "/proc",
];

/// How many links are followed before a path counts as leading nowhere, as the system does.
const MOST_LINKS: usize = 32;

const BUFFER: usize = 128 * 1024;

/// The real path of what `path` leads to.
pub(crate) fn real_path(path: &Path) -> Result<AbsolutePath, FileProblem> {
    let real = fs::canonicalize(path).map_err(|error| problem(&error))?;
    let own = |path: &Path| OF_THE_ONE_WHO_LOOKS.iter().any(|own| path.starts_with(own));
    if own(path) || own(&real) {
        return Err(FileProblem::WrongKind);
    }
    AbsolutePath::from_path(&real).map_err(|_| FileProblem::Path)
}

/// The real path of the regular file `path` leads to, or none when it leads to none.
pub(crate) fn real_path_of_file(path: &Path) -> Result<Option<AbsolutePath>, FileProblem> {
    let found = real_path(path).and_then(|real| {
        let found = fs::symlink_metadata(real.as_path()).map_err(|error| problem(&error))?;
        Ok(found.is_file().then_some(real))
    });
    match found {
        Err(FileProblem::Missing | FileProblem::WrongKind) => Ok(None),
        found => found,
    }
}

/// Opens the regular file at `path` for reading. No link is followed at its end, and nothing else is
/// opened that could be seen before: a device can act when it is opened. A pipe that came in between
/// does not hold the call up.
pub(crate) fn open(path: &Path) -> Result<File, FileProblem> {
    let is_file = |found: io::Result<Metadata>| match found {
        Ok(found) if found.is_file() => Ok(()),
        Ok(_) => Err(FileProblem::WrongKind),
        Err(error) => Err(problem(&error)),
    };
    is_file(fs::symlink_metadata(path))?;
    let flags = OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_NOCTTY;
    let file = File::options()
        .read(true)
        .custom_flags(flags.bits())
        .open(path)
        .map_err(|error| problem(&error))?;
    is_file(file.metadata())?;
    Ok(file)
}

/// The digest of everything `file` holds and how long that is, or none when it is more than `most`
/// bytes. `each` is given every part that was read, so that what it keeps is what was digested.
pub(crate) fn digest(
    file: &File,
    most: u64,
    mut each: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<Option<(Digest, u64)>> {
    // Known without reading it. One that grows meanwhile is stopped below.
    if file.metadata()?.len() > most {
        return Ok(None);
    }
    let mut source = file.take(most.saturating_add(1));
    let mut hash = Sha256::new();
    let mut buffer = vec![0; BUFFER];
    let mut length = 0;
    loop {
        let part = match source.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => &buffer[..count],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        length += part.len() as u64;
        if length > most {
            return Ok(None);
        }
        hash.update(part);
        each(part)?;
    }
    Ok(Some((Digest::from_bytes(hash.finalize().into()), length)))
}

/// Whether this user may run what stands at `path`.
pub(crate) fn may_run(path: &Path) -> bool {
    may(path, AccessFlags::X_OK).is_ok()
}

/// Whether this user's programs could make the absolute `path` lead to another content: they own, or
/// may write to, the file, a folder above it, or a link or a folder on the way. An owner can give
/// themselves the right to write at any time, so a file of theirs that nobody may write to counts.
/// What cannot be told counts too.
///
/// Where this is false, it stays so whatever they do.
pub(crate) fn could_change(path: &Path) -> bool {
    let parts = |path: &Path| -> Vec<OsString> {
        let parts = path.components().rev();
        parts.map(|part| part.as_os_str().to_owned()).collect()
    };
    let mut at = PathBuf::new();
    let mut ahead = parts(path);
    let mut links = 0;
    while let Some(part) = ahead.pop() {
        if part == ".." {
            at.pop();
            continue;
        }
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(found) if is_in_reach(found.uid(), Uid::effective().as_raw(), may_write(&at)) => {
                return true;
            }
            Ok(found) if found.is_symlink() => {
                links += 1;
                let Some(target) = fs::read_link(&at).ok().filter(|_| links <= MOST_LINKS) else {
                    return true;
                };
                at.pop();
                ahead.extend(parts(&target));
            }
            Ok(_) => {}
            Err(_) => return true,
        }
    }
    false
}

/// Whether `user` could change what `owner` has, given whether they may write to it now.
fn is_in_reach(owner: u32, user: u32, may_write: bool) -> bool {
    owner == user || may_write
}

/// Whether this user may write to what `path` leads to. What cannot be told counts as a yes.
fn may_write(path: &Path) -> bool {
    !matches!(
        may(path, AccessFlags::W_OK),
        Err(Errno::EACCES | Errno::EPERM | Errno::EROFS)
    )
}

fn may(path: &Path, access: AccessFlags) -> nix::Result<()> {
    faccessat(AT_FDCWD, path, access, AtFlags::AT_EACCESS)
}

/// The executable file of this name in the first place of the search path that has one.
pub(crate) fn search(name: &str) -> Option<PathBuf> {
    SEARCH_PATH
        .split(':')
        .map(|place| Path::new(place).join(name))
        .find(|path| path.is_file() && may_run(path))
}

/// Which state a file was in. Whatever changes its content moves the time of its last change, which no
/// program can set back, though a change through a mapping of the file into memory may do so late.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    place: (u64, u64),
    length: u64,
    changed: (i64, i64),
}

impl Stamp {
    /// The state of the open file `file`.
    pub(crate) fn of(file: &File) -> io::Result<Self> {
        file.metadata().map(Self::from)
    }

    /// The state of what stands at `path` itself.
    pub(crate) fn at(path: &Path) -> io::Result<Self> {
        fs::symlink_metadata(path).map(Self::from)
    }
}

impl From<Metadata> for Stamp {
    fn from(found: Metadata) -> Self {
        Self {
            place: (found.dev(), found.ino()),
            length: found.len(),
            changed: (found.ctime(), found.ctime_nsec()),
        }
    }
}

/// What the system's answer means for a file that was to be used.
fn problem(error: &io::Error) -> FileProblem {
    let is_absent = matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    );
    let leads_nowhere = [Errno::ELOOP, Errno::ENAMETOOLONG, Errno::EINVAL]
        .iter()
        .any(|known| error.raw_os_error() == Some(*known as i32));
    if is_absent || leads_nowhere {
        FileProblem::Missing
    } else {
        FileProblem::Unreadable
    }
}

#[cfg(test)]
mod tests;
