//! Letting go of the locks a process holds by a file.

use std::fs::File;

/// Lets a lock go. Closing its file is not enough: a program that is being started has it open until
/// it begins.
pub(super) fn release(file: &File) {
    if let Err(error) = file.unlock() {
        tracing::debug!(%error, "a lock could not be let go");
    }
}

/// Lets go of a lock whose file names the process that has it.
pub(super) fn release_named(file: &File) {
    if let Err(error) = file.set_len(0) {
        tracing::debug!(%error, "a lock still names the process that had it");
    }
    release(file);
}
