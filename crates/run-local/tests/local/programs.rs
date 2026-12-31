//! Programs that a test writes and then runs.

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

/// Puts a shell program that does what the `script` says at `path`.
///
/// Another process writes it. Linux starts no program that is open for writing, and one that a test beside this
/// one starts at that moment would hold the file open, had this process opened it.
pub(crate) fn write_program(path: &Path, script: &str) {
    let mut writes = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 700 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = writes.stdin.take().unwrap();
    input
        .write_all(format!("#!/bin/sh\n{script}\n").as_bytes())
        .unwrap();
    drop(input);
    assert!(writes.wait().unwrap().success(), "{}", path.display());
}
