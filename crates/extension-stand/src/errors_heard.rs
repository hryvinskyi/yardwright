//! What a program prints beside its answer, through a pipe: the pipe ends when nobody is left who could
//! print there, and a file would not tell.

use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use nix::fcntl::OFlag;
use nix::sys::stat::Mode;
use nix::unistd::mkfifo;

/// How much of it is kept, in bytes.
const KEPT: usize = 16 * 1024;

/// How long what was ended with the program has to be gone.
const GONE: Duration = Duration::from_secs(1);

const POLL: Duration = Duration::from_millis(5);

/// A pipe that a program will print to.
pub(crate) struct Errors {
    reader: File,
    /// A writer of its own, without which the pipe would end before the program begins.
    writer: File,
}

/// What came through it.
pub(crate) struct Heard {
    /// The beginning of it.
    pub(crate) errors: String,
    /// Whether somebody could still print there after the program had ended.
    pub(crate) is_open: bool,
}

impl Errors {
    /// Makes the pipe at `path`, where nothing is.
    pub(crate) fn at(path: &Path) -> io::Result<Self> {
        mkfifo(path, Mode::S_IRUSR | Mode::S_IWUSR)?;
        // Whoever opens a pipe to write waits for a reader, and a reader that does not block waits for nobody.
        let reader = OpenOptions::new()
            .read(true)
            .custom_flags(OFlag::O_NONBLOCK.bits())
            .open(path)?;
        let writer = OpenOptions::new().write(true).open(path)?;
        Ok(Self { reader, writer })
    }

    /// Reads until the program `has_ended` and everything that it started is gone, or should be.
    pub(crate) fn hear(self, has_ended: &AtomicBool) -> io::Result<Heard> {
        let Self { mut reader, writer } = self;
        let mut writer = Some(writer);
        let mut gone_by = None;
        let mut kept = Vec::new();
        let mut buffer = [0; 8 * 1024];
        let is_open = loop {
            match reader.read(&mut buffer) {
                Ok(0) => break false,
                Ok(length) => {
                    let left = KEPT.saturating_sub(kept.len());
                    kept.extend(buffer.iter().take(length.min(left)));
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => thread::sleep(POLL),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
            if has_ended.load(Ordering::Relaxed) {
                writer = None;
                let gone_by = gone_by.get_or_insert_with(|| Instant::now() + GONE);
                if Instant::now() > *gone_by {
                    break true;
                }
            }
        };
        drop(writer);
        Ok(Heard {
            errors: String::from_utf8_lossy(&kept).into_owned(),
            is_open,
        })
    }
}
