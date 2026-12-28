//! Whether a merge commit holds just what git makes of the two commits it joins.

use std::io;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use yw_domain::commit::CommitSha;
use yw_run::PublicationTarget;

use super::{TreeError, Trees, git, git_command};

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
        let merged = merge_tree(git_command(&self.checkout), own, brought)
            .env("GIT_ATTR_SOURCE", own.as_str())
            .output()?;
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
        match merged.status.code() {
            Some(0) => {
                let tree = format!("{merge}^{{tree}}");
                let held = git(&self.checkout, ["rev-parse", "--verify", "--quiet", &tree])?;
                Ok(String::from_utf8_lossy(&merged.stdout).trim() == held.trim())
            }
            // The two conflict, so whatever settled that is a person's.
            Some(1) => Ok(false),
            _ => Err(TreeError::Refused {
                command: "merge-tree".to_owned(),
                said: "the merge could not be made again".to_owned(),
            }),
        }
    }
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
    merge_tree(command, own, brought)
}

/// `git`, set up as the caller needs it, asked for the merge of the two commits as a tree.
fn merge_tree(mut git: Command, own: &CommitSha, brought: &CommitSha) -> Command {
    git.args(["merge-tree", "--write-tree", "--no-messages"])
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
    let said = String::from_utf8_lossy(&said);
    let mut numbers = said
        .split_whitespace()
        .nth(2)
        .unwrap_or_default()
        .split('.')
        .map_while(|number| number.parse::<u32>().ok());
    Ok((numbers.next(), numbers.next()) >= (Some(2), Some(41)))
}
