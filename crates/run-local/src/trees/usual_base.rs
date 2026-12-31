//! The branch of the remote that work usually begins from.

use std::path::Path;

use super::{TreeError, git};

/// What a checkout says of the branch that work usually begins from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsualBase {
    /// The one that `origin` names as its first, as `origin/main`.
    Named(String),
    /// It does not know which branch of `origin` is the first one.
    Unknown,
    /// It has no `origin`.
    NoOrigin,
}

/// The branch that work in the `checkout` usually begins from.
///
/// # Errors
/// [`TreeError`] when git does not say.
pub fn usual_base(checkout: &Path) -> Result<UsualBase, TreeError> {
    let names = "--format=%(symref:short)";
    let base = git(
        checkout,
        ["for-each-ref", names, "refs/remotes/origin/HEAD"],
    )?;
    if !base.is_empty() {
        return Ok(UsualBase::Named(base));
    }
    let remotes = git(checkout, ["remote"])?;
    Ok(if remotes.lines().any(|remote| remote == "origin") {
        UsualBase::Unknown
    } else {
        UsualBase::NoOrigin
    })
}
