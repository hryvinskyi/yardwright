//! The remotes of a checkout, by which the name of a base says where the work against it goes.

use std::collections::BTreeSet;

use thiserror::Error;

use yw_domain::radar::BranchName;

/// The remotes of a checkout, by their names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Remotes(BTreeSet<String>);

/// Why a branch cannot be the base in place of another: the work would go elsewhere.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error(
    "'{branch}' is a branch of the remote {remote} here, and the work of runs goes to {goes_to}"
)]
pub struct OtherRemote {
    /// The branch.
    pub branch: BranchName,
    /// The remote its name leads to.
    pub remote: String,
    /// The remote the work goes to.
    pub goes_to: String,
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
    /// [`OtherRemote`] when work against it would go to another remote than work against `base`.
    pub fn beside(&self, base: &str, branch: &BranchName) -> Result<String, OtherRemote> {
        let of = self.split(base).0;
        let named = of
            .as_ref()
            .map_or_else(|| branch.to_string(), |remote| format!("{remote}/{branch}"));
        let (goes_to, remote) = (published_to(of), published_to(self.split(&named).0));
        if remote == goes_to {
            return Ok(named);
        }
        Err(OtherRemote {
            branch: branch.clone(),
            remote,
            goes_to,
        })
    }
}
