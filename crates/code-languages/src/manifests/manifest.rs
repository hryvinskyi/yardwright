//! A manifest that is written in JSON.

use std::ops::Range;

use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;
use yw_code_model::place::Site;

use super::json::{Form, Json};
use super::text::ManifestText;

/// A manifest or a lock file that could be parsed.
pub(super) struct Manifest<'f> {
    text: ManifestText<'f>,
    root: Json<'f>,
}

impl<'f> Manifest<'f> {
    /// Parses a manifest.
    ///
    /// # Errors
    /// The [`Gap`] that it leaves when it is no text or no table of JSON.
    pub(super) fn read(path: &'f RelativePath, bytes: &'f [u8], form: Form) -> Result<Self, Gap> {
        let text = ManifestText::read(path, bytes)?;
        let broken = |at, detail: &str| text.gap(GapReason::GrammarError, Some(at), detail);
        let root = Json::parse(text.all(), form).map_err(|error| {
            let detail = error.to_string();
            broken(error.at, &detail)
        })?;
        if !root.is_table() {
            return Err(broken(root.span(), "the file holds no JSON object"));
        }
        Ok(Self { text, root })
    }

    pub(super) const fn path(&self) -> &'f RelativePath {
        self.text.path()
    }

    pub(super) const fn root(&self) -> &Json<'f> {
        &self.root
    }

    pub(super) fn name(&self) -> Option<&str> {
        self.root.get("name")?.text()
    }

    pub(super) fn site(&self, at: Range<usize>) -> Option<Site> {
        self.text.site(at)
    }

    /// Tells of a path in the manifest that leads to no file.
    pub(super) fn missing(&self, path: &str, at: Range<usize>) -> Gap {
        self.text.gap(GapReason::UnresolvedName, Some(at), path)
    }

    /// Tells of an entry that gives names to modules in a way that is not known here.
    pub(super) fn unread_names(&self, entry: &str, at: Range<usize>) -> Gap {
        self.text.gap(GapReason::NamesUnread, Some(at), entry)
    }
}
