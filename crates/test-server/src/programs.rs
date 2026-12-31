//! Programs that a test puts in place and starts at once.

use std::io;
#[cfg(unix)]
use std::io::Write as _;
use std::path::Path;
#[cfg(unix)]
use std::process::{Command, Stdio};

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
    let copied = Command::new("cp").arg(from).arg(to).status()?;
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

/// Puts a shell program that does what the `script` says at `path`.
///
/// Another process writes it. Linux starts no program that is open for writing, and one that a test beside this
/// one starts at that moment would hold the file open, had this process opened it.
///
/// # Errors
///
/// When it cannot be written.
#[cfg(unix)]
pub fn write_program(path: &Path, script: &str) -> io::Result<()> {
    let mut writes = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 700 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()?;
    if let Some(mut input) = writes.stdin.take() {
        input.write_all(format!("#!/bin/sh\n{script}\n").as_bytes())?;
    }
    let wrote = writes.wait()?;
    if wrote.success() {
        return Ok(());
    }
    Err(io::Error::other(format!("sh ended with {wrote}")))
}
