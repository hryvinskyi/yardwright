//! The files of a candidate that an older version does not take back.

use std::collections::BTreeSet;

use yw_candidate::{ChangeName, Revision};
use yw_domain::commit::CommitSha;
use yw_domain::paths::RelPath;
use yw_domain::proposal::{ByHand, ByHandFile, ProposedCandidate, ProposedName};

use super::publication::DoneByHand;
use super::trials::commit_of;
use crate::trees::{Assembled, TreeError, Trees};

/// What a person has to do when the version of a candidate is taken back, of the work that is `left` to
/// one: that whose files the candidate changes. `joined` are its changes in the order in which they were
/// joined onto `base`. A file that several of them change is named with each. A path that no pattern can be
/// held against is counted for all the work, since nobody else would tell of it.
///
/// # Errors
/// [`TreeError`] when git cannot say, or cannot join the changes.
pub fn done_by_hand(
    trees: &Trees,
    left: &[DoneByHand],
    base: &Revision,
    joined: &[(&ChangeName, &Revision)],
) -> Result<Vec<ByHand>, TreeError> {
    if left.is_empty() {
        return Ok(Vec::new());
    }
    let base = commit_of(base)?;
    let brought = brought(trees, &base, joined)?;
    let mut room = ProposedCandidate::MOST_FILES;
    let mut told = Vec::new();
    for work in left {
        let mut files = Vec::new();
        let mut more = 0_u32;
        for (path, change) in &brought {
            let path = RelPath::parse(path);
            let is_meant = |path| work.files.iter().any(|glob| glob.is_match(path));
            if !path.as_ref().map_or(true, is_meant) {
                continue;
            }
            if let (Ok(path), Ok(change)) = (path, ProposedName::parse(change.as_str()))
                && room > 0
            {
                room -= 1;
                files.push(ByHandFile { path, change });
            } else {
                more = more.saturating_add(1);
            }
        }
        if !files.is_empty() || more > 0 {
            told.push(ByHand {
                what: work.what.clone(),
                files,
                more,
            });
        }
    }
    Ok(told)
}

/// The files in which all the changes together differ from `base`, by their paths, each with the changes
/// that brought it there.
fn brought<'a>(
    trees: &Trees,
    base: &CommitSha,
    joined: &[(&'a ChangeName, &Revision)],
) -> Result<BTreeSet<(String, &'a ChangeName)>, TreeError> {
    let assembly = trees.assembly()?;
    let mut brought = BTreeSet::new();
    let mut before = base.clone();
    for (change, revision) in joined {
        let after = match assembly.join(&before, &commit_of(revision)?)? {
            Assembled::At(after) => after,
            Assembled::Conflict(_) => {
                return Err(TreeError::Unreadable("how the changes were joined"));
            }
        };
        let files = trees.differing(&before, &after)?;
        brought.extend(files.into_iter().map(|file| (file, *change)));
        before = after;
    }
    let left = trees.differing(base, &before)?;
    brought.retain(|(file, _)| left.contains(file));
    Ok(brought)
}
