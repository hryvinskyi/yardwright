//! A tree as a person has it: the commit that it stands at, and what in it is no part of that commit.

use std::io;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use yw_domain::commit::CommitSha;

use super::TreeError;
use super::brought_in::named;
use super::copied::the_first;
use super::git::{git, git_as_committed};
use super::kept_out::{entries, in_words, untracked};
use super::overlooked::Overlooked;

/// A tree at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AsItStands {
    /// The top of it.
    pub(crate) top: PathBuf,
    /// The commit.
    pub(crate) commit: CommitSha,
    /// The files of the commit that are otherwise in the tree or in the index.
    changed: Vec<String>,
    /// The files of the commit of which git does not say how they are.
    overlooked: Overlooked,
    /// The files that git neither knows nor ignores.
    new: Vec<String>,
}

impl AsItStands {
    /// The tree that `folder` is in; none when it has no commit yet.
    ///
    /// # Errors
    /// [`TreeError`] when there is no tree, git cannot say, or it looks for the files in another folder.
    pub(crate) fn of(folder: &Path) -> Result<Option<Self>, TreeError> {
        let top = PathBuf::from(git(folder, ["rev-parse", "--show-toplevel"])?);
        if !is_top_of(&top, folder)? {
            return Err(TreeError::Elsewhere);
        }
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
        let compared = git_as_committed(&top)
            // Otherwise a file with the text of a link counts as that link where the repository says so.
            .args(["-c", "core.symlinks=true"])
            .args(compare)
            .output()?;
        let words = |files: Vec<Vec<u8>>| files.iter().map(|file| in_words(file)).collect();
        Ok(Some(Self {
            changed: words(entries("diff", compared)?),
            overlooked: Overlooked::of(&top, &commit)?,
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

    /// Why git cannot say whether all are; none when it can.
    pub(crate) fn overlooked(&self) -> Option<String> {
        self.overlooked.why()
    }

    /// The first of the files that git neither knows nor ignores, and how many more there are.
    pub(crate) fn new_files(&self) -> Option<String> {
        in_short(&self.new)
    }
}

/// Why git cannot say whether the files of `tree` are as its commit has them; none when they are.
///
/// # Errors
/// [`TreeError`] when they are not, or git cannot be asked.
pub(crate) fn overlooked_in(tree: &Path) -> Result<Option<String>, TreeError> {
    let stands = match AsItStands::of(tree) {
        Err(error @ TreeError::Elsewhere) => return Ok(Some(error.to_string())),
        stands => stands?,
    };
    if stands.as_ref().and_then(AsItStands::changed).is_some() {
        return Err(TreeError::WorkChanged(
            "the assigned worktree has uncommitted changes",
        ));
    }
    Ok(stands.and_then(|stands| stands.overlooked()))
}

/// Whether `top` is the folder where the tree around `folder` begins by its files. The setting
/// `core.worktree` can have git name any other folder.
fn is_top_of(top: &Path, folder: &Path) -> io::Result<bool> {
    let folder = folder.canonicalize()?;
    let begins = |above: &&Path| {
        let git = above.join(".git");
        git.is_file() || git.join("HEAD").symlink_metadata().is_ok()
    };
    let Some(first) = folder.ancestors().find(begins) else {
        return Ok(false);
    };
    // One folder can have two paths without links, as one on the volume of the data has on macOS.
    let (first, top) = (first.metadata()?, top.metadata()?);
    Ok((first.dev(), first.ino()) == (top.dev(), top.ino()))
}

fn in_short(files: &[String]) -> Option<String> {
    (!files.is_empty()).then(|| the_first(files, ", "))
}
