//! The text of one file, and what is told of places in it.

use std::ops::Range;

use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;
use yw_code_model::place::{Lines, Site, Span};

use crate::parts::limits::shortened;

/// The text of a file.
#[derive(Debug, Clone)]
pub(crate) struct FileText<'f> {
    path: &'f RelativePath,
    lines: Lines<'f>,
    text: &'f str,
}

/// The largest file of a kind that is read.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Largest {
    pub(crate) bytes: usize,
    /// What is said of a larger one.
    pub(crate) rule: &'static str,
}

impl<'f> FileText<'f> {
    /// The text of these bytes.
    ///
    /// # Errors
    /// The [`Gap`] that a file leaves when it is no text or too large.
    pub(crate) fn read(
        path: &'f RelativePath,
        bytes: &'f [u8],
        largest: Largest,
    ) -> Result<Self, Gap> {
        let gap = |reason, detail: &str| Gap {
            path: Some(path.clone()),
            detail: Some(shortened(detail)),
            ..Gap::new(reason)
        };
        if bytes.len() > largest.bytes {
            return Err(gap(GapReason::FileTooLarge, largest.rule));
        }
        let lines =
            Lines::of(bytes).map_err(|error| gap(GapReason::FileTooLarge, &error.to_string()))?;
        let text = std::str::from_utf8(bytes)
            .map_err(|_| gap(GapReason::GrammarError, "the file is not UTF-8"))?;
        Ok(Self { path, lines, text })
    }

    pub(crate) const fn path(&self) -> &'f RelativePath {
        self.path
    }

    pub(crate) const fn all(&self) -> &'f str {
        self.text
    }

    pub(crate) fn site(&self, at: Range<usize>) -> Option<Site> {
        let start = u32::try_from(at.start).ok()?;
        let end = u32::try_from(at.end).ok()?;
        self.lines.site(Span { start, end })
    }

    pub(crate) fn gap(&self, reason: GapReason, at: Option<Range<usize>>, detail: &str) -> Gap {
        Gap {
            path: Some(self.path.clone()),
            site: at.and_then(|at| self.site(at)),
            detail: Some(shortened(detail)),
            ..Gap::new(reason)
        }
    }
}
