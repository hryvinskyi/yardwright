//! The branch of the remote that work usually begins from.

use std::path::Path;

use super::git::git;
use super::{Remotes, TreeError};

/// What a checkout says of the branch that work usually begins from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsualBase {
    /// The one that the `remote` names as its first, as `origin/main`.
    Named { remote: String, base: String },
    /// It does not know which branch of this remote is the first one.
    Unknown(String),
    /// Nothing says to which of these remotes work goes.
    AnyOf(Vec<String>),
    /// It has no remote.
    NoRemote,
}

/// The branch that work in the `checkout` usually begins from.
///
/// # Errors
/// [`TreeError`] when git does not say.
pub fn usual_base(checkout: &Path) -> Result<UsualBase, TreeError> {
    let remotes = Remotes::new(git(checkout, ["remote"])?.lines().map(str::to_owned));
    let Some(remote) = remotes.usual() else {
        let names = remotes.names();
        return Ok(if names.is_empty() {
            UsualBase::NoRemote
        } else {
            UsualBase::AnyOf(names)
        });
    };
    let head = format!("refs/remotes/{remote}/HEAD");
    let base = git(
        checkout,
        ["for-each-ref", "--format=%(symref:short)", &head],
    )?;
    Ok(if base.is_empty() {
        UsualBase::Unknown(remote)
    } else {
        UsualBase::Named { remote, base }
    })
}
