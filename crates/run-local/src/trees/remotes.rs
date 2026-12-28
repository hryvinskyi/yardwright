//! The remotes of a checkout, by which the name of a base says where the work against it goes.

use std::collections::BTreeSet;

use thiserror::Error;

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;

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
pub(crate) fn is_no_branch(name: &BranchName) -> bool {
    let name = name.as_str();
    let is_commit = matches!(name.len(), 40 | 64) && CommitSha::parse(name).is_ok();
    is_commit || name == "HEAD" || name.starts_with("refs/")
}

/// The remote that work against a base is pushed to: the one the base is a branch of, else `origin`.
pub(super) fn published_to(remote: Option<String>) -> String {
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
        if is_told_twice || is_no_branch(branch) {
            return Err(NotBeside::NoBranch(branch.clone()));
        }
        let named = of
            .as_ref()
            .map_or_else(|| branch.to_string(), |remote| format!("{remote}/{branch}"));
        let (goes_to, remote) = (published_to(of), published_to(self.split(&named).0));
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
