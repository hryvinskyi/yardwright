//! What snapshots are published as, and which of them a target names.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::Moment;
use crate::snapshot::Revision;

/// The longest name of a branch, in bytes.
const MOST_BRANCH_BYTES: usize = 1024;

/// What a snapshot is published as.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// The state of a branch.
    Branch(String),
    /// The revision at which a branch left its base. It is kept to tell what that branch changes, and
    /// for nothing else.
    BaseOf(String),
}

impl Target {
    /// Whether the name of its branch could be one.
    pub(super) fn is_named(&self) -> bool {
        let (Self::Branch(name) | Self::BaseOf(name)) = self;
        !name.is_empty() && name.len() <= MOST_BRANCH_BYTES && !name.contains(char::is_control)
    }
}

/// Where a target stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pointer {
    /// The generation it names.
    pub generation: u64,
    /// How often the pointer has moved, going back included. A pointer that went away and came back
    /// is told by this from one that never moved.
    pub moved: u64,
    /// The revision of the generation.
    pub revision: Revision,
}

/// The target does not stand where it was expected.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("the target was published again meanwhile")]
pub struct PointerMoved {
    /// Where it stands; none when it has nothing.
    pub now: Option<Pointer>,
}

impl Pointer {
    /// The pointer after it moved to a generation, which it does only from where it was expected.
    ///
    /// # Errors
    /// [`PointerMoved`] when it stands elsewhere.
    pub fn follow(
        now: Option<&Self>,
        expected: Option<&Self>,
        generation: u64,
        revision: &Revision,
    ) -> Result<Self, PointerMoved> {
        if now != expected {
            return Err(PointerMoved { now: now.cloned() });
        }
        Ok(Self {
            generation,
            moved: now.map_or(0, |now| now.moved).saturating_add(1),
            revision: revision.clone(),
        })
    }
}

/// A generation as far as it decides whether it stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    /// Its number.
    pub number: u64,
    /// Until when somebody goes on reading it.
    pub leased_until: Option<Moment>,
}

/// The numbers of the generations of a target that nothing holds any more. The newest `keep` stay,
/// the one that the pointer names, and those with a lease that is not over.
pub fn outlived(generations: &[Held], pointer: Option<u64>, keep: u32, now: Moment) -> Vec<u64> {
    let mut newest: Vec<u64> = generations.iter().map(|held| held.number).collect();
    newest.sort_unstable_by(|one, other| other.cmp(one));
    newest.truncate(usize::try_from(keep).unwrap_or(usize::MAX));
    generations
        .iter()
        .filter(|held| {
            !newest.contains(&held.number)
                && pointer != Some(held.number)
                && held.leased_until.is_none_or(|until| until <= now)
        })
        .map(|held| held.number)
        .collect()
}
