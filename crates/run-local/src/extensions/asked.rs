//! What an extension is asked about work.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::time::Duration;

use yw_domain::commit::CommitSha;
use yw_extension::{CheckRequest, Settings};
use yw_extension_host::Installed;

/// Work that is to be judged.
pub(crate) struct AskedAbout<'a> {
    /// What the check is called.
    pub(crate) check: &'a str,
    /// What it is set to.
    pub(crate) settings: &'a Settings,
    /// Where the work lies.
    pub(crate) tree: &'a Path,
    /// What the tree stands at.
    pub(crate) commit: &'a CommitSha,
    /// The file that names the files of that commit.
    pub(crate) files: &'a Path,
    /// What is told of the work beside that.
    pub(crate) context: &'a BTreeMap<String, String>,
}

impl<'a> AskedAbout<'a> {
    /// The request to `installed`, which has so much time `left`.
    ///
    /// # Errors
    /// A path of the work is not UTF-8.
    pub(crate) fn request(
        &self,
        installed: &Installed,
        left: Duration,
    ) -> io::Result<CheckRequest<'a>> {
        Ok(CheckRequest {
            protocol: installed.protocol(),
            check: self.check.into(),
            tree: as_text(self.tree)?.into(),
            commit: self.commit.as_str().into(),
            files: as_text(self.files)?.into(),
            settings: Cow::Borrowed(self.settings),
            seconds_left: whole_seconds(left),
            context: Cow::Borrowed(self.context),
        })
    }
}

/// How many seconds there are `left`, a part of one counted as a whole one: whoever is told of none begins
/// nothing.
pub(super) fn whole_seconds(left: Duration) -> u64 {
    let part = u64::from(left.subsec_nanos() > 0);
    left.as_secs().saturating_add(part)
}

/// The `path` as an extension is told it.
pub(super) fn as_text(path: &Path) -> io::Result<&str> {
    path.to_str()
        .ok_or_else(|| io::Error::other("the path of the work is not UTF-8"))
}

#[cfg(test)]
#[path = "asked_tests.rs"]
mod tests;
