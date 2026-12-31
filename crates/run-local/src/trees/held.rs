//! The refs of yw's own that keep commits, so that git does not clear them away.

use yw_domain::commit::CommitSha;

use super::git::git;
use super::{TreeError, Trees};

impl Trees {
    /// Keeps `commit` by the ref `name`, so that git does not clear it away.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn hold(&self, name: &str, commit: &CommitSha) -> Result<(), TreeError> {
        git(self.checkout(), ["update-ref", name, commit.as_str()]).map(drop)
    }

    /// Takes away every ref under `folder`, which ends with a slash.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn let_go_under(&self, folder: &str) -> Result<(), TreeError> {
        for name in self.kept_under(folder)? {
            git(
                self.checkout(),
                ["update-ref", "-d", &format!("{folder}{name}")],
            )?;
        }
        Ok(())
    }
}
