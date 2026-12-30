//! How the text of a manifest or a lock file is read.

use yw_code_model::gaps::Gap;
use yw_code_model::names::RelativePath;

use crate::file_text::{FileText, Largest};

const LARGEST: Largest = Largest {
    bytes: 64 * 1024 * 1024,
    rule: "a manifest is read up to a size of 64 MiB",
};

/// The text of a manifest or a lock file.
///
/// # Errors
/// The [`Gap`] that a file leaves when it is no text or too large.
pub(super) fn read<'f>(path: &'f RelativePath, bytes: &'f [u8]) -> Result<FileText<'f>, Gap> {
    FileText::read(path, bytes, LARGEST)
}
