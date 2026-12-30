//! The text of one manifest, and what is told of places in it.

use std::ops::Range;

use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;
use yw_code_model::place::{Lines, Site, Span};

use crate::parts::limits::shortened;

/// The largest manifest or lock file that is read, in bytes.
const MOST_BYTES: usize = 64 * 1024 * 1024;

/// The text of a manifest or a lock file.
#[derive(Debug, Clone)]
pub(super) struct ManifestText<'f> {
    path: &'f RelativePath,
    lines: Lines<'f>,
    text: &'f str,
}

impl<'f> ManifestText<'f> {
    /// The text of these bytes.
    ///
    /// # Errors
    /// The [`Gap`] that a file leaves when it is no text or too large.
    pub(super) fn read(path: &'f RelativePath, bytes: &'f [u8]) -> Result<Self, Gap> {
        let gap = |reason, detail: &str| Gap {
            path: Some(path.clone()),
            detail: Some(shortened(detail)),
            ..Gap::new(reason)
        };
        if bytes.len() > MOST_BYTES {
            let detail = "a manifest is read up to a size of 64 MiB";
            return Err(gap(GapReason::FileTooLarge, detail));
        }
        let lines =
            Lines::of(bytes).map_err(|error| gap(GapReason::FileTooLarge, &error.to_string()))?;
        let text = std::str::from_utf8(bytes)
            .map_err(|_| gap(GapReason::GrammarError, "the file is not UTF-8"))?;
        Ok(Self { path, lines, text })
    }

    pub(super) const fn path(&self) -> &'f RelativePath {
        self.path
    }

    pub(super) const fn all(&self) -> &'f str {
        self.text
    }

    pub(super) fn site(&self, at: Range<usize>) -> Option<Site> {
        let start = u32::try_from(at.start).ok()?;
        let end = u32::try_from(at.end).ok()?;
        self.lines.site(Span { start, end })
    }

    pub(super) fn gap(&self, reason: GapReason, at: Option<Range<usize>>, detail: &str) -> Gap {
        Gap {
            path: Some(self.path.clone()),
            site: at.and_then(|at| self.site(at)),
            detail: Some(shortened(detail)),
            ..Gap::new(reason)
        }
    }
}
