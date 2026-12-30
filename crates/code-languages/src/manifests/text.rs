//! How the text of a manifest or a lock file is read.

use std::ops::Range;

use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;
use yw_code_model::place::Site;

use crate::file_text::{FileText, Largest};

const LARGEST: Largest = Largest {
    bytes: 64 * 1024 * 1024,
    rule: "a manifest is read up to a size of 64 MiB",
};

/// The mark of the byte order that some editors write before a text. It is no part of what the text
/// says.
const MARK: char = '\u{feff}';

/// The text of a manifest or a lock file. Its places are counted from behind the mark of the byte
/// order, and told as they are in the file.
#[derive(Debug, Clone)]
pub(super) struct ManifestText<'f> {
    file: FileText<'f>,
    text: &'f str,
    /// How many bytes stand before the text.
    before: usize,
}

impl<'f> ManifestText<'f> {
    /// The text of a file.
    ///
    /// # Errors
    /// The [`Gap`] that a file leaves when it is no text or too large.
    pub(super) fn read(path: &'f RelativePath, bytes: &'f [u8]) -> Result<Self, Gap> {
        let file = FileText::read(path, bytes, LARGEST)?;
        let whole = file.all();
        let text = whole.strip_prefix(MARK).unwrap_or(whole);
        Ok(Self {
            before: whole.len() - text.len(),
            text,
            file,
        })
    }

    pub(super) const fn path(&self) -> &'f RelativePath {
        self.file.path()
    }

    pub(super) const fn all(&self) -> &'f str {
        self.text
    }

    pub(super) fn site(&self, at: Range<usize>) -> Option<Site> {
        self.file.site(self.in_file(&at))
    }

    pub(super) fn gap(&self, reason: GapReason, at: Option<Range<usize>>, detail: &str) -> Gap {
        let at = at.map(|at| self.in_file(&at));
        self.file.gap(reason, at, detail)
    }

    const fn in_file(&self, at: &Range<usize>) -> Range<usize> {
        self.before + at.start..self.before + at.end
    }
}
