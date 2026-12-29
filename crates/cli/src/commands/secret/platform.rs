//! What is asked of the system: the way to the socket, and whether something is piped in.
//!
//! Any program of the same user can take the socket's place, and that is why no message holds a value.
//! What another user can write to is kept out here: the directory and the socket have to be the
//! person's own, closed to everybody else, and no links.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use yw_secret::wire;

use super::client::{Door, Shut};

/// The way to the socket in the host process's directory.
pub(super) struct SocketDoor {
    directory: PathBuf,
    socket: PathBuf,
}

impl SocketDoor {
    /// The one under `home`.
    pub(super) fn under(home: &Path) -> Self {
        Self {
            directory: wire::directory(home),
            socket: wire::socket(home),
        }
    }
}

/// What `error` says about the way to the host process.
fn shut(error: &io::Error) -> Shut {
    let kind = error.kind();
    if kind == ErrorKind::NotFound {
        Shut::Absent
    } else if matches!(kind, ErrorKind::PermissionDenied | ErrorKind::InvalidInput) {
        Shut::Barred
    } else {
        // A socket whose queue is full refuses as one nobody listens at does.
        Shut::Full
    }
}

#[cfg(unix)]
mod system {
    use std::fs::{self, Metadata};
    use std::io;
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::time::Duration;

    use super::{Door, Shut, SocketDoor, shut};
    use crate::commands::secret::client::Line;

    /// How long the other end may take to read what is sent.
    const SENDING: Duration = Duration::from_secs(5);

    impl Door for SocketDoor {
        type Line = UnixStream;

        fn open(&self) -> Result<UnixStream, Shut> {
            trust(&self.directory, |found| found.file_type().is_dir())?;
            trust(&self.socket, |found| found.file_type().is_socket())?;
            let line = UnixStream::connect(&self.socket).map_err(|error| shut(&error))?;
            // Where the limit is not taken, the other end is gone and a write does not wait.
            let _ = line.set_write_timeout(Some(SENDING));
            Ok(line)
        }
    }

    impl Line for UnixStream {
        fn wait_for(&self, limit: Option<Duration>) -> io::Result<()> {
            self.set_read_timeout(limit)
        }
    }

    /// Passes when what stands at `path`, without following a link, is of the right kind and this
    /// user's alone.
    fn trust(path: &Path, is_of_the_kind: impl Fn(&Metadata) -> bool) -> Result<(), Shut> {
        let found = fs::symlink_metadata(path).map_err(|error| shut(&error))?;
        let me = nix::unistd::geteuid().as_raw();
        if is_of_the_kind(&found) && is_private(me, found.uid(), found.mode()) {
            Ok(())
        } else {
            Err(Shut::Untrusted(path.display().to_string()))
        }
    }

    /// Whether a directory or a socket of the user `owner`, with the permission bits `mode`, is the
    /// user `me`'s alone.
    pub(super) fn is_private(me: u32, owner: u32, mode: u32) -> bool {
        owner == me && mode & 0o077 == 0
    }

    /// Whether standard input is a pipe, a socket or a file, and no terminal or device. Nothing is read
    /// from it.
    pub(in crate::commands::secret) fn is_something_piped_in() -> bool {
        use std::os::fd::AsFd;

        let input = io::stdin().as_fd().try_clone_to_owned();
        let found = input.and_then(|input| fs::File::from(input).metadata());
        found.is_ok_and(|found| {
            let kind = found.file_type();
            kind.is_fifo() || kind.is_socket() || kind.is_file()
        })
    }
}

#[cfg(not(unix))]
mod system {
    use std::io::{self, Empty};
    use std::time::Duration;

    use super::{Door, Shut, SocketDoor, shut};
    use crate::commands::secret::client::Line;

    impl Door for SocketDoor {
        type Line = Empty;

        /// There is no host process here, and nothing that says whose a socket would be.
        fn open(&self) -> Result<Empty, Shut> {
            std::fs::symlink_metadata(&self.socket).map_err(|error| shut(&error))?;
            Err(Shut::Untrusted(self.directory.display().to_string()))
        }
    }

    impl Line for Empty {
        fn wait_for(&self, _limit: Option<Duration>) -> io::Result<()> {
            Ok(())
        }
    }

    /// Nothing is asked of a person here.
    pub(in crate::commands::secret) fn is_something_piped_in() -> bool {
        false
    }
}

#[cfg(all(test, unix))]
use system::is_private;
pub(super) use system::is_something_piped_in;

#[cfg(all(test, unix))]
mod tests;
