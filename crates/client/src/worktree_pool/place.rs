//! Where on the disk the worktrees of a pool can live.

use std::path::Path;

use yw_domain::worktree::settings::PoolFault;

use crate::paths::resolved;

/// Whether the worktrees of the checkout at `checkout` can be made in `root`, wherever links lead: beside
/// the checkout, in a directory that takes something new or can be made in the one above it.
///
/// # Errors
/// The [`PoolFault`] that keeps them from it.
pub(super) fn check_root(checkout: &Path, root: &Path) -> Result<(), PoolFault> {
    let (lies, checkout) = (resolved(root), resolved(checkout));
    if lies.starts_with(&checkout) {
        return Err(PoolFault::InsideCheckout);
    }
    if checkout.starts_with(&lies) {
        return Err(PoolFault::AroundCheckout);
    }
    // Also a link that leads nowhere is there: no directory can be made in its place.
    if root.is_symlink() || root.exists() {
        return takes_something_new(root);
    }
    let above = root.parent().filter(|above| above.is_dir());
    above.map_or(Err(PoolFault::NoParent), takes_something_new)
}

/// Whether something can be made in `directory`. Only trying tells: beside its mode, the disk and the
/// system have a say.
fn takes_something_new(directory: &Path) -> Result<(), PoolFault> {
    tempfile::tempfile_in(directory)
        .map(drop)
        .map_err(|_| PoolFault::NotWritable)
}
