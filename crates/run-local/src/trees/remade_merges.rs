//! Whether a merge commit holds just what git makes of the two commits it joins.

use std::io;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use yw_domain::commit::CommitSha;
use yw_run::PublicationTarget;

use super::git::{git, git_command};
use super::{TreeError, Trees};

impl Trees {
    /// Whether the commit `at` does nothing but join `own` and `brought`, in this order: it holds just
    /// what Git makes of the two in a run's tree. One whose conflicts an agent settled holds its work.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn joins(
        &self,
        at: &CommitSha,
        own: &CommitSha,
        brought: &CommitSha,
    ) -> Result<bool, TreeError> {
        let commit = ["rev-list", "--parents", "--max-count=1", at.as_str()];
        if git(&self.checkout, commit)? != format!("{at} {own} {brought}") {
            return Ok(false);
        }
        let merged = merging_in_a_tree(&self.checkout, &[], own, brought).output()?;
        self.holds(at, &merged)
    }

    /// Whether `merge`, at the publication's branch, holds just what Git itself makes of the
    /// published commit and `brought`. One whose conflict a person settled, or that anything was
    /// added to, does not.
    ///
    /// # Errors
    /// The commits could not be fetched from the publication's destination, or Git could not merge
    /// them.
    pub fn is_plain_merge(
        &self,
        base: &str,
        target: &PublicationTarget,
        merge: &CommitSha,
        brought: &CommitSha,
    ) -> Result<bool, TreeError> {
        let destination = self.checked_destination(base, target)?;
        let branch = format!("refs/heads/{}", target.branch);
        self.fetch(&self.checkout, &destination, &branch)?;
        let merged = self.within_budget(
            merging_as_the_forge_does(&self.checkout, &target.head, brought),
            "merge-tree",
        )?;
        self.holds(merge, &merged)
    }

    /// Whether `merge` holds just what Git `merged` when it made that merge again.
    fn holds(&self, merge: &CommitSha, merged: &Output) -> Result<bool, TreeError> {
        match Made::of(merged)? {
            Made::Whole(made) => {
                let tree = format!("{merge}^{{tree}}");
                let held = git(&self.checkout, ["rev-parse", "--verify", "--quiet", &tree])?;
                Ok(made == held)
            }
            // Whatever settled that is a person's.
            Made::Conflicting(_) => Ok(false),
        }
    }
}

/// What Git made of two commits as a tree.
pub(super) enum Made<'o> {
    /// They merge cleanly, into the tree of this name.
    Whole(&'o str),
    /// They conflict. This is what Git printed of where, in the way it was asked to.
    Conflicting(&'o [u8]),
}

impl<'o> Made<'o> {
    /// Reads what came of a [`merge_tree`]. Git ends in the same way after a conflict and where it does
    /// not have one of the commits, and names a tree after a conflict alone.
    pub(super) fn of(merged: &'o Output) -> Result<Self, TreeError> {
        let mut said = merged.stdout.splitn(2, |byte| matches!(byte, 0 | b'\n'));
        let tree = said.next().and_then(|tree| str::from_utf8(tree).ok());
        let tree = tree.filter(|tree| !tree.is_empty());
        match (merged.status.code(), tree) {
            (Some(0), Some(tree)) => Ok(Self::Whole(tree)),
            (Some(1), Some(_)) => Ok(Self::Conflicting(said.next().unwrap_or_default())),
            _ => Err(TreeError::Refused {
                command: "merge-tree".to_owned(),
                said: String::from_utf8_lossy(&merged.stderr).trim().to_owned(),
            }),
        }
    }
}

/// The merge of the two commits as a tree, made as Git makes it in a run's tree on `own`: by the
/// attributes that commit has. Git prints it as the `options` say.
pub(super) fn merging_in_a_tree(
    dir: &Path,
    options: &[&str],
    own: &CommitSha,
    brought: &CommitSha,
) -> Command {
    let mut command = merge_tree(git_command(dir), options, own, brought);
    command.env("GIT_ATTR_SOURCE", own.as_str());
    command
}

/// The merge of the two commits as a tree, made without this machine's own ways to merge: the forge
/// knows neither its merge drivers and attributes nor its settings for renames.
fn merging_as_the_forge_does(dir: &Path, own: &CommitSha, brought: &CommitSha) -> Command {
    let no_attributes = if own.as_str().len() == 64 {
        "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321"
    } else {
        "4b825dc642cb6eb9a060e54bf8d69288fbee4904"
    };
    let mut command = git_command(dir);
    command
        .env("GIT_ATTR_SOURCE", no_attributes)
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .args(["-c", "core.attributesFile=/dev/null"])
        .args(["-c", "merge.renames=true"])
        .args(["-c", "merge.renameLimit=7000"])
        .args(["-c", "merge.directoryRenames=conflict"])
        .args(["-c", "merge.renormalize=false"]);
    merge_tree(command, &[], own, brought)
}

/// `git`, set up as the caller needs it, asked for the merge of the two commits as a tree.
fn merge_tree(mut git: Command, options: &[&str], own: &CommitSha, brought: &CommitSha) -> Command {
    git.args(["merge-tree", "--write-tree", "--no-messages"])
        .args(options)
        .args([own.as_str(), brought.as_str()])
        .stdin(Stdio::null());
    git
}

/// Whether the Git of this machine merges two commits without a work tree and without the attributes
/// of the checkout, as [`Trees::is_plain_merge`] has it do: Git 2.41 and newer.
///
/// # Errors
/// Git could not be started.
pub fn remakes_merges() -> io::Result<bool> {
    let said = Command::new("git").arg("--version").output()?.stdout;
    Ok(is_able(&String::from_utf8_lossy(&said)))
}

/// Whether the Git that `said` this of its version is one of those.
pub(super) fn is_able(said: &str) -> bool {
    let mut numbers = said
        .split_whitespace()
        .nth(2)
        .unwrap_or_default()
        .split('.')
        .map_while(|number| number.parse::<u32>().ok());
    (numbers.next(), numbers.next()) >= (Some(2), Some(41))
}
