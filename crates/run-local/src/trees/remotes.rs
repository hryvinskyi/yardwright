//! The remotes of a checkout, by which the name of a base says where the work against it goes.

use std::collections::BTreeSet;

use thiserror::Error;

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::run::setup::BranchPrefix;

use super::{TreeError, Trees, git, run};

/// The remotes of a checkout, by their names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Remotes(BTreeSet<String>);

/// Why a branch cannot be the base in place of another.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NotBeside {
    /// The work would go elsewhere.
    #[error(
        "'{branch}' is a branch of the remote {remote} here, and the work of runs goes to {goes_to}"
    )]
    OtherRemote {
        /// The branch.
        branch: BranchName,
        /// The remote its name leads to.
        remote: String,
        /// The remote the work goes to.
        goes_to: String,
    },
    /// Git takes the name for something else, or finds nothing by it.
    #[error(
        "there is no branch by the name '{0}' alone: name one without its remote, and not as HEAD, refs/… or a commit"
    )]
    NoBranch(BranchName),
}

/// Whether Git takes this `name` for something else than a branch, on a remote too. The whole name of a
/// commit is always that commit; what can be the short one of a commit can name a branch as well.
pub(crate) fn is_no_branch(name: &str) -> bool {
    let is_commit = matches!(name.len(), 40 | 64) && CommitSha::parse(name).is_ok();
    is_commit || name == "HEAD" || name.starts_with("refs/")
}

/// The remote that work against a base is pushed to: the one the base is a branch of, else `origin`.
fn published_to(remote: Option<String>) -> String {
    remote.unwrap_or_else(|| "origin".to_owned())
}

impl Remotes {
    /// The remotes of these names.
    pub fn new(names: impl IntoIterator<Item = String>) -> Self {
        Self(names.into_iter().collect())
    }

    /// The remote `base` is a branch of, if it is one, and the branch's name there.
    pub fn split<'b>(&self, base: &'b str) -> (Option<String>, &'b str) {
        match base.split_once('/') {
            Some((remote, branch)) if self.0.contains(remote) => (Some(remote.to_owned()), branch),
            _ => (None, base),
        }
    }

    /// The branch `branch` where `base` is one: of the same remote, or of the checkout itself.
    ///
    /// # Errors
    /// [`NotBeside`] when work against it would go to another remote than work against `base`, and when
    /// no branch has such a name, or it is told with its remote where that is known.
    pub fn beside(&self, base: &str, branch: &BranchName) -> Result<String, NotBeside> {
        let of = self.split(base).0;
        let is_told_twice = of.is_some() && self.split(branch.as_str()).0 == of;
        let named = of
            .as_ref()
            .map_or_else(|| branch.to_string(), |remote| format!("{remote}/{branch}"));
        let (remote, name) = self.split(&named);
        if is_told_twice || is_no_branch(name) {
            return Err(NotBeside::NoBranch(branch.clone()));
        }
        let (goes_to, remote) = (published_to(of), published_to(remote));
        if remote == goes_to {
            return Ok(named);
        }
        Err(NotBeside::OtherRemote {
            branch: branch.clone(),
            remote,
            goes_to,
        })
    }
}

impl Trees {
    /// The remote `base` is a branch of, if it is one, and the branch's name there.
    pub(super) fn split<'b>(&self, base: &'b str) -> Result<(Option<String>, &'b str), TreeError> {
        if !base.contains('/') {
            return Ok((None, base));
        }
        let (remote, branch) = self.remotes()?.split(base);
        Ok((remote, branch))
    }

    /// The remotes of the checkout.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list them.
    pub fn remotes(&self) -> Result<Remotes, TreeError> {
        let listed = git(&self.checkout, ["remote"])?;
        Ok(Remotes::new(listed.lines().map(str::to_owned)))
    }

    /// The branch `branch` where `base` is one: of the same remote, or of the checkout itself.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes, when work against that branch would go to another
    /// remote than work against `base`, and when the checkout is to have the branch and does not.
    pub fn beside(&self, base: &str, branch: &BranchName) -> Result<String, TreeError> {
        let remotes = self.remotes()?;
        let named = remotes.beside(base, branch)?;
        // A remote can have got the branch since it was last asked.
        if remotes.split(&named).0.is_some() || self.has_branch(branch)? {
            return Ok(named);
        }
        Err(NotBeside::NoBranch(branch.clone()).into())
    }

    /// Whether Git takes `name` for a branch of the checkout. By a name alone it finds tags, branches of
    /// remotes and marks of its own as well.
    ///
    /// # Errors
    /// [`TreeError`] when git could not be run.
    pub fn has_branch(&self, name: &BranchName) -> Result<bool, TreeError> {
        let branch = format!("refs/heads/{name}");
        let kept = run(&self.checkout, ["show-ref", "--verify", "--quiet", &branch])?;
        let asked = ["rev-parse", "--verify", "--quiet", "--symbolic-full-name"];
        let found = run(&self.checkout, asked.into_iter().chain([name.as_str()]))?;
        // A branch can stand for another one, whose name Git then answers.
        let is_found = String::from_utf8_lossy(&found.stdout).starts_with("refs/heads/");
        Ok(kept.status.success() && is_found)
    }

    /// The remote a branch published against `base` is pushed to: the one `base` is a branch of,
    /// else `origin`.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes.
    pub fn remote_of(&self, base: &str) -> Result<String, TreeError> {
        Ok(published_to(self.split(base)?.0))
    }

    /// The branch that keeps Git from making any that begins with `prefix`: one of the checkout, or one
    /// of the remote that work against `base` goes to, as that was last fetched.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes or the branches.
    pub fn in_the_way_of(
        &self,
        prefix: &BranchPrefix,
        base: &str,
    ) -> Result<Option<BranchName>, TreeError> {
        let kept = [
            "refs/heads/".to_owned(),
            format!("refs/remotes/{}/", self.remote_of(base)?),
        ];
        let stems = || {
            kept.iter()
                .flat_map(|kept| prefix.stems().map(move |stem| (kept, stem)))
        };
        let list = ["for-each-ref".to_owned(), "--format=%(refname)".to_owned()];
        let list = list
            .into_iter()
            .chain(stems().map(|(kept, stem)| format!("{kept}{stem}")));
        // Git lists what lies under each name as well, and that is in nobody's way.
        let listed = git(&self.checkout, list)?;
        let listed: Vec<&str> = listed.lines().collect();
        let taken = stems().find(|(kept, stem)| listed.contains(&format!("{kept}{stem}").as_str()));
        Ok(taken.map(|(_, stem)| BranchName::parse(stem)).transpose()?)
    }

    /// The name of the branch `base` is on the forge.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes.
    pub fn forge_branch<'b>(&self, base: &'b str) -> Result<&'b str, TreeError> {
        Ok(self.split(base)?.1)
    }
}
