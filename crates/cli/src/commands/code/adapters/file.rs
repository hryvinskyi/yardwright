//! The file of a program: what it holds, and that nobody else can put something else into it.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use sha2::{Digest as _, Sha256};
use yw_code_model::digest::Digest;

/// The digest of a program's file.
///
/// # Errors
/// Why it may not be started, for a person.
pub(super) fn digest(path: &Path) -> Result<Digest, String> {
    let shown = path.display();
    let about = fs::symlink_metadata(path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            format!("{shown} is not there")
        } else {
            format!("{shown} cannot be looked at: {error}")
        }
    })?;
    if about.is_symlink() {
        let led = fs::canonicalize(path).map(|file| format!(" to {}", file.display()));
        return Err(format!(
            "{shown} is a link{}: name the file itself",
            led.unwrap_or_default()
        ));
    }
    if !about.is_file() {
        return Err(format!("{shown} is no file"));
    }
    if is_open_to_others(&about) {
        return Err(format!(
            "others may write {shown}: take that right from them, as with chmod go-w"
        ));
    }
    read(path).map_err(|error| format!("{shown} cannot be read: {error}"))
}

#[cfg(unix)]
fn is_open_to_others(about: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;

    let is_own = [0, nix::unistd::geteuid().as_raw()].contains(&about.uid());
    !is_own || about.mode() & 0o022 != 0
}

/// No program is started where this cannot be told.
#[cfg(not(unix))]
fn is_open_to_others(_about: &fs::Metadata) -> bool {
    false
}

fn read(path: &Path) -> io::Result<Digest> {
    let mut file = File::open(path)?;
    let mut digest = Sha256::new();
    let mut part = vec![0; 64 * 1024];
    loop {
        let read = file.read(&mut part)?;
        if read == 0 {
            break;
        }
        digest.update(part.get(..read).unwrap_or_default());
    }
    let digest: String = digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Digest::parse(&digest).map_err(io::Error::other)
}
