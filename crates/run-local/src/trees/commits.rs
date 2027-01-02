//! The commits of the checkout: which one a name stands for, which are here or are brought from a remote,
//! and how they stand to one another.

use std::collections::BTreeSet;
use std::path::Path;

use yw_domain::commit::CommitSha;

use super::git::{git, has_commit, run};
use super::{TreeError, Trees};

/// What came of looking for a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Obtained {
    /// The checkout has it.
    Here,
    /// It does not, and no remote that was asked gave it.
    NotGiven,
    /// It does not, and nothing says which of these remotes to ask.
    NotAsked(Vec<String>),
}

impl Trees {
    /// Fetches `base` when it is a remote's branch, also into a checkout that fetches only others by itself, and
    /// none of the tags behind it.
    pub(super) fn refresh(&self, base: &str) -> Result<(), TreeError> {
        if let (Some(remote), branch) = self.split(base)? {
            // The remote's HEAD stands for a branch, and is none itself.
            let wanted = if branch == "HEAD" {
                branch.to_owned()
            } else {
                format!("+refs/heads/{branch}:refs/remotes/{base}")
            };
            self.git_remote(
                &self.checkout,
                "fetch",
                ["fetch", "--quiet", "--no-tags", &remote, &wanted],
            )?;
        }
        Ok(())
    }

    /// Brings what `wanted` names at `destination` into `dir`'s repository, and changes no ref.
    pub(super) fn fetch(
        &self,
        dir: &Path,
        destination: &str,
        wanted: &str,
    ) -> Result<(), TreeError> {
        self.git_remote(
            dir,
            "fetch",
            [
                "fetch",
                "--quiet",
                "--no-tags",
                "--no-write-fetch-head",
                "--",
                destination,
                wanted,
            ],
        )
        .map(drop)
    }

    /// The commit that `name` stands for, as git understands it; none when it stands for nothing. The
    /// branch of a remote that it is or begins with is brought up to date first.
    ///
    /// # Errors
    /// [`TreeError`] when the remote does not answer or git could not be run.
    pub fn commit_named(&self, name: &str) -> Result<Option<CommitSha>, TreeError> {
        let branch = ["~", "^", ":", "@{"].iter().fold(name, |branch, way_on| {
            branch
                .split_once(way_on)
                .map_or(branch, |(branch, _)| branch)
        });
        self.refresh(branch)?;
        // A tag, or a branch of the checkout, can have the same short name.
        let commit = match self.split(branch)?.0 {
            Some(_) => format!("refs/remotes/{name}^{{commit}}"),
            None => format!("{name}^{{commit}}"),
        };
        let look = [
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &commit,
        ];
        let found = run(self.checkout(), look)?;
        if !found.status.success() {
            return Ok(None);
        }
        let found = String::from_utf8_lossy(&found.stdout);
        Ok(Some(CommitSha::parse(found.trim_end())?))
    }

    /// Looks for `commit` in the checkout, and then at the remotes that `bases` are branches of and at the usual
    /// one. No ref changes for that.
    ///
    /// # Errors
    /// [`TreeError`] when git could not be run, or the time was up.
    pub fn obtain(&self, commit: &CommitSha, bases: &[&str]) -> Result<Obtained, TreeError> {
        if has_commit(self.checkout(), commit)? {
            return Ok(Obtained::Here);
        }
        let remotes = self.remotes()?;
        let named = bases.iter().filter_map(|base| remotes.split(base).0);
        let mut asked: Vec<String> = Vec::new();
        for remote in named.chain(remotes.usual()) {
            if !asked.contains(&remote) {
                asked.push(remote);
            }
        }
        if asked.is_empty() {
            return Ok(Obtained::NotAsked(remotes.names()));
        }
        for remote in &asked {
            if self.obtain_from(commit, remote)? {
                return Ok(Obtained::Here);
            }
        }
        Ok(Obtained::NotGiven)
    }

    /// Whether the checkout has `commit`, once the `remote` was asked for it. No ref changes for that.
    pub(super) fn obtain_from(&self, commit: &CommitSha, remote: &str) -> Result<bool, TreeError> {
        if has_commit(self.checkout(), commit)? {
            return Ok(true);
        }
        match self.fetch(self.checkout(), remote, commit.as_str()) {
            Ok(()) => Ok(has_commit(self.checkout(), commit)?),
            Err(TreeError::Refused { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Whether the checkout has `commit`. No remote is asked.
    ///
    /// # Errors
    /// [`TreeError`] when git could not be run.
    pub fn is_here(&self, commit: &CommitSha) -> Result<bool, TreeError> {
        Ok(has_commit(self.checkout(), commit)?)
    }

    /// Whether the two commits have one in common that both come after. In a shallow clone it may not be
    /// known.
    ///
    /// # Errors
    /// [`TreeError`] when git could not be run.
    pub fn are_related(&self, one: &CommitSha, other: &CommitSha) -> Result<bool, TreeError> {
        let look = ["merge-base", one.as_str(), other.as_str()];
        Ok(run(self.checkout(), look)?.status.success())
    }

    /// `commit` and all before it that `base` does not hold; nothing when `base` holds it.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn beyond(
        &self,
        base: &CommitSha,
        commit: &CommitSha,
    ) -> Result<BTreeSet<CommitSha>, TreeError> {
        let without = format!("^{base}");
        let listed = git(self.checkout(), ["rev-list", commit.as_str(), &without])?;
        let commits = listed.lines().map(CommitSha::parse);
        Ok(commits.collect::<Result<_, _>>()?)
    }

    /// The first line of what the author of `commit` wrote.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn subject_of(&self, commit: &CommitSha) -> Result<String, TreeError> {
        let look = ["show", "--no-patch", "--no-show-signature", "--format=%s"];
        git(self.checkout(), look.into_iter().chain([commit.as_str()]))
    }
}
