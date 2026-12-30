//! What single entries of a manifest say.

use std::ops::Range;

use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;
use yw_code_model::place::Site;

use crate::manifests::json::Json;
use crate::manifests::text::ManifestText;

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
    pub(super) fn read(path: &'f RelativePath, bytes: &'f [u8]) -> Result<Self, Gap> {
        let text = ManifestText::read(path, bytes)?;
        let broken = |at, detail: &str| text.gap(GapReason::GrammarError, Some(at), detail);
        let root = Json::parse(text.all()).map_err(|error| {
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
}

/// The namespaces that the code of a package begins with, by the entry that says how it is loaded.
pub(super) fn namespaces(autoload: Option<&Json<'_>>) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    for standard in ["psr-4", "psr-0"] {
        let own = autoload.and_then(|autoload| autoload.get(standard));
        for entry in own.map(Json::entries).unwrap_or_default() {
            // Without a sign for namespaces it is the beginning of the names of classes.
            let space = namespace(entry.key());
            if entry.key().ends_with('\\') && !space.is_empty() && !found.contains(&space) {
                found.push(space);
            }
        }
    }
    found
}

pub(super) fn namespace(text: &str) -> Vec<String> {
    let parts = text.split('\\').filter(|part| !part.is_empty());
    parts.map(str::to_owned).collect()
}
