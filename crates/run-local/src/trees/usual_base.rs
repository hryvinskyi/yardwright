//! The branch of the remote that work usually begins from.

use std::path::Path;

use super::{TreeError, git};

/// The branch that `origin` names as its first one, as `origin/main`; `None` where the `checkout` does not
/// know one.
///
/// # Errors
/// [`TreeError`] when git does not say.
pub fn usual_base(checkout: &Path) -> Result<Option<String>, TreeError> {
    let names = "--format=%(symref:short)";
    let base = git(
        checkout,
        ["for-each-ref", names, "refs/remotes/origin/HEAD"],
    )?;
    Ok((!base.is_empty()).then_some(base))
}
