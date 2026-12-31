//! A tree in which the commands of a project run on one commit after another: what of the ones before is left
//! in it, and how it goes when none is to come.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::ffi::OsStringExt as _;
use std::path::Path;

use yw_domain::commit::CommitSha;

use super::checkout::Checkout;
use super::git::{answered, git, run};
use super::{TreeError, Trees};

/// How many files git is told of at once: what a command is started with has to fit in one call.
const AT_ONCE: usize = 200;

/// What a tree has to hold of a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parts {
    /// All of it.
    All,
    /// All but its submodules, which stand where the commit before had them until a command updates them.
    AllButSubmodules,
}

/// The files of a tree that no commit has and git does not ignore. A repository made in it is one of them.
#[derive(Debug)]
pub struct NewFiles(BTreeSet<OsString>);

impl Trees {
    /// Whether `tree` still holds these `parts` of the commit `at` as they are, whatever was added to it.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn still_holds(
        &self,
        tree: &Path,
        at: &CommitSha,
        parts: Parts,
    ) -> Result<bool, TreeError> {
        let submodules = match parts {
            Parts::All => "--ignore-submodules=untracked",
            Parts::AllButSubmodules => "--ignore-submodules=all",
        };
        let status = ["status", "--porcelain", "--untracked-files=no", submodules];
        let head = git(tree, ["rev-parse", "HEAD"])?;
        Ok(head == at.as_str() && git(tree, status)?.is_empty())
    }

    /// The new files that are in `tree`.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn new_in(&self, tree: &Path) -> Result<NewFiles, TreeError> {
        let list = ["ls-files", "--others", "--exclude-standard", "-z"];
        let listed = answered("ls-files", run(tree, list)?)?;
        let files = listed.split(|byte| *byte == 0);
        let files = files.filter(|file| !file.is_empty());
        let files = files.map(|file| OsString::from_vec(file.to_vec()));
        Ok(NewFiles(files.collect()))
    }

    /// Takes `tree`, which was opened for the commands of the project, to the commit `at`. Whatever they
    /// changed or added is gone, but for what git ignores. A branch that one of them checked out there stays
    /// where it is. A submodule goes to where `at` has it only when its repository has that commit already.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn turn_to(&self, tree: &Path, at: &CommitSha) -> Result<(), TreeError> {
        self.registered(tree)?;
        check_out(tree, at)?;
        // Once more forced, it removes a repository too that was made within the tree.
        git(tree, ["clean", "--quiet", "-ffd"])?;
        for submodule in Checkout::of(tree)?.put_submodules_back()? {
            submodule.git(&["clean", "--quiet", "-ffd"])?;
        }
        Ok(())
    }

    /// Has `tree` be at the commit `at` as it was `before` a command changed it, so that the next one finds
    /// what was made ready for it. What the command added is gone, but for what git ignores, what lies in a
    /// submodule and a directory with nothing in it. A new file that it changed or deleted itself stays so.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn put_right(
        &self,
        tree: &Path,
        at: &CommitSha,
        before: &NewFiles,
    ) -> Result<(), TreeError> {
        self.registered(tree)?;
        // Of a file that the index has and the commit has not, a forced checkout deletes the file too.
        git(tree, ["read-tree", "--reset", at.as_str()])?;
        check_out(tree, at)?;
        let now = self.new_in(tree)?;
        let added: Vec<&OsString> = now.0.difference(&before.0).collect();
        let clean = ["--literal-pathspecs", "clean", "--quiet", "-ffd", "--"];
        for some in added.chunks(AT_ONCE) {
            let files = some.iter().map(|file| file.as_os_str());
            git(tree, clean.iter().map(OsStr::new).chain(files))?;
        }
        Checkout::of(tree)?.put_submodules_back().map(drop)
    }

    /// Clears away `tree`, where whoever opened it ended before that, with whatever git left of it.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot, or some of it cannot be deleted.
    pub fn clear_opened(&self, tree: &Path) -> Result<(), TreeError> {
        let place = |tree: &Path| Some(tree.parent()?.canonicalize().ok()?.join(tree.file_name()?));
        let Some(wanted) = place(tree) else {
            return Ok(());
        };
        let known = self.worktrees()?;
        if known.iter().any(|one| place(one).as_ref() == Some(&wanted)) {
            self.discard(tree)?;
        }
        // Git forgets a tree also when it could not delete all of its files.
        match fs::remove_dir_all(tree) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(TreeError::NotDeleted {
                tree: tree.to_owned(),
                error,
            }),
            Ok(()) | Err(_) => Ok(()),
        }
    }
}

fn check_out(tree: &Path, at: &CommitSha) -> Result<(), TreeError> {
    let to = ["checkout", "--quiet", "--force", "--detach", at.as_str()];
    git(tree, to).map(drop)
}
