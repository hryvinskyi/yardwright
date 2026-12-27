//! Programs that a test puts in place and starts at once.

use std::io;
use std::path::Path;

/// Copies the program at `from` to `to`, ready to be started.
///
/// Linux starts no file that is open for writing, and a program that another test starts at that
/// moment holds every open file of this process until it runs itself. So a process of its own writes
/// the copy, whose open files no other test hands on.
///
/// # Errors
///
/// When the copy cannot be made.
#[cfg(unix)]
pub fn copy_program(from: &Path, to: &Path) -> io::Result<()> {
    let copied = std::process::Command::new("cp")
        .arg(from)
        .arg(to)
        .status()?;
    if copied.success() {
        return Ok(());
    }
    Err(io::Error::other(format!("cp ended with {copied}")))
}

/// Copies the program at `from` to `to`, ready to be started.
///
/// # Errors
///
/// When the copy cannot be made.
#[cfg(not(unix))]
pub fn copy_program(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::copy(from, to).map(|_| ())
}
