//! What is left in a file of what a command printed.

use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::Path;

/// The last `most` bytes of `file` at most, and whether there is more before them.
///
/// # Errors
/// It cannot be read.
pub(super) fn end_of(file: &Path, most: u64) -> io::Result<(String, bool)> {
    let mut file = File::open(file)?;
    let from = file.metadata()?.len().saturating_sub(most);
    file.seek(SeekFrom::Start(from))?;
    let mut end = Vec::new();
    file.read_to_end(&mut end)?;
    Ok((String::from_utf8_lossy(&end).into_owned(), from > 0))
}
