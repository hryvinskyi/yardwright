//! A tree as a person has it: the commit that it stands at, and what in it is no part of that commit.

use std::path::{Path, PathBuf};

use yw_domain::commit::CommitSha;

use super::TreeError;
use super::brought_in::named;
use super::copied::the_first;
use super::git::git;
use super::kept_out::{in_words, listed, untracked};

/// A tree at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AsItStands {
    /// The top of it.
    pub(crate) top: PathBuf,
    /// The commit.
    pub(crate) commit: CommitSha,
    /// The files of the commit that are otherwise in the tree or in the index.
    changed: Vec<String>,
    /// The files that git neither knows nor ignores.
    new: Vec<String>,
}

impl AsItStands {
    /// The tree that `folder` is in; none when it has no commit yet.
    ///
    /// # Errors
    /// [`TreeError`] when there is no tree, or git cannot say.
    pub(crate) fn of(folder: &Path) -> Result<Option<Self>, TreeError> {
        let top = PathBuf::from(git(folder, ["rev-parse", "--show-toplevel"])?);
        let Some(commit) = named(&top, "HEAD^{commit}")? else {
            return Ok(None);
        };
        let compare = [
            "diff",
            "--name-only",
            "-z",
            "--no-relative",
            "--no-renames",
            "--no-ext-diff",
            "--ignore-submodules=none",
            commit.as_str(),
            "--",
        ];
        let words = |files: Vec<Vec<u8>>| files.iter().map(|file| in_words(file)).collect();
        Ok(Some(Self {
            changed: words(listed(&top, "diff", &compare)?),
            new: words(untracked(&top, &[])?),
            commit,
            top,
        }))
    }

    /// The first of the files that are not as the commit has them, and how many more there are; none when
    /// all are.
    pub(crate) fn changed(&self) -> Option<String> {
        in_short(&self.changed)
    }

    /// The first of the files that git neither knows nor ignores, and how many more there are.
    pub(crate) fn new_files(&self) -> Option<String> {
        in_short(&self.new)
    }
}

fn in_short(files: &[String]) -> Option<String> {
    (!files.is_empty()).then(|| the_first(files, ", "))
}
