//! Whether a commit in the pull request of a run is the forge's, made of the run's work and a base.

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_run::PublicationTarget;
use yw_run_local::{GhForge, Trees};

use super::open_pull::not_brought_back;
use super::publication::forge_failure;
use crate::failure::Failure;

/// Whether the commit `shown` is what the forge made of the work published as `target` and a base that the pull
/// request had then or has `now`. `base` names the former in the settings.
///
/// # Errors
/// A [`Failure`] when the forge or git does not say.
pub(super) fn is_the_forges_merge(
    trees: &Trees,
    forge: &GhForge,
    base: &str,
    target: &PublicationTarget,
    now: &BranchName,
    shown: &CommitSha,
) -> Result<bool, Failure> {
    let mut bases = vec![(base.to_owned(), target.clone())];
    if *now != target.base {
        let base = trees.beside(base, now).map_err(not_brought_back)?;
        let target = PublicationTarget {
            base: now.clone(),
            ..target.clone()
        };
        bases.push((base, target));
    }
    for (base, target) in &bases {
        let brought = forge.base_merged_by(target, shown).map_err(forge_failure)?;
        let Some(brought) = brought else {
            continue;
        };
        let is_plain = trees.is_plain_merge(base, target, shown, &brought);
        if is_plain.map_err(not_brought_back)? {
            return Ok(true);
        }
    }
    Ok(false)
}
