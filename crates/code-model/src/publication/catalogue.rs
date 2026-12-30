//! What an archive tells of publications, targets and generations.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{Faults, PackKind, Pointer, PublicationState, Refusal, Target};
use crate::digest::{Digest, Digester};
use crate::gaps::StopReason;
use crate::reader::Coverage;
use crate::snapshot::{Revision, Shelf};

/// After how many seconds a publication that nobody touched is given up.
pub const PATIENCE_SECONDS: i64 = 24 * 60 * 60;

/// A moment in seconds since the beginning of 1970, as the caller's clock says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Moment(pub i64);

impl Moment {
    /// Whether what was touched last at this moment is given up by now.
    pub const fn is_forgotten(self, now: Self) -> bool {
        now.0.saturating_sub(self.0) >= PATIENCE_SECONDS
    }
}

/// Who publishes, by a text that only the caller understands.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PublisherId(pub String);

/// A published snapshot, by its shelf and the name it has there.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SnapshotRef {
    /// Whose it is.
    pub shelf: Shelf,
    /// The name of one generation of one target.
    pub snapshot: Digest,
}

/// What a publication is found by. It tells nothing of other publications.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PublicationId {
    /// The shelf it is for.
    pub shelf: Shelf,
    /// Its name there.
    pub name: Digest,
}

impl PublicationId {
    /// The id of what a publisher begins for the `attempt`th time.
    pub fn of(shelf: &Shelf, by: &PublisherId, content: Digest, attempt: u64) -> Self {
        let mut digester = Digester::new();
        digester
            .part(by.0.as_bytes())
            .part(content.as_bytes())
            .number(attempt);
        Self {
            shelf: shelf.clone(),
            name: digester.finish(),
        }
    }
}

/// What is asked for by digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskedKind {
    /// The facts of files, each by its own digest.
    Facts,
    /// The texts of files, each by the digest of the file.
    Texts,
}

impl AskedKind {
    /// The kind of the packs in which it is sent.
    pub const fn packs(self) -> PackKind {
        match self {
            Self::Facts => PackKind::Facts,
            Self::Texts => PackKind::Texts,
        }
    }
}

/// A publication as it stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Publication {
    /// What it is found by.
    pub id: PublicationId,
    /// Who publishes.
    pub by: PublisherId,
    /// What is published.
    pub target: Target,
    /// The revision it is of.
    pub revision: Revision,
    /// How far it is.
    pub state: PublicationState,
    /// What was found when it was turned down.
    pub faults: Faults,
    /// When it was begun.
    pub begun: Moment,
    /// When its publisher last did something for it.
    pub touched: Moment,
}

/// What became of a pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    /// Whether everything in it was there already.
    pub was_there: bool,
}

/// What a check came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Checked {
    /// The snapshot is whole and can be published.
    Whole,
    /// This limit of the budget ended it. The next check goes on from there.
    Stopped(StopReason),
    /// The snapshot was turned down for good.
    Refused {
        /// Why.
        reason: Refusal,
        /// What is missing or does not hold.
        faults: Faults,
    },
}

/// What a publication ended in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Published {
    /// The generation that the snapshot is.
    pub generation: u64,
    /// Where the target stands now.
    pub pointer: Pointer,
    /// Whether the generation was there before, by this publication or by another of the same
    /// snapshot.
    pub was_there: bool,
}

/// A published snapshot among those of its target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Generation {
    /// Its number, which no other generation of the target ever has.
    pub number: u64,
    /// The name it is read by.
    pub snapshot: Digest,
    /// The revision it is of.
    pub revision: Revision,
    /// Where the revision left the default branch.
    pub base: Option<Revision>,
    /// When it was made, in RFC 3339.
    pub built_at: Option<String>,
    /// How many files it has.
    pub files: u64,
    /// How many bytes these files have.
    pub bytes: u64,
    /// How well they are covered.
    pub coverage: Coverage,
    /// Whether their texts are there too.
    pub texts: bool,
}

/// One move of a pointer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Move {
    /// Which move it was, counted from one.
    pub moved: u64,
    /// The generation it led to.
    pub generation: u64,
    /// Who moved it.
    pub by: PublisherId,
    /// When.
    pub at: Moment,
    /// The revision that the target was at before.
    pub replaced: Option<Revision>,
    /// Whether the revision was put there although it does not come after that one.
    pub out_of_order: bool,
    /// Whether it went to a generation that was there already.
    pub back: bool,
}

/// A target with everything that is kept of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetState {
    /// The target.
    pub target: Target,
    /// Where it stands.
    pub pointer: Pointer,
    /// Its generations, the newest first.
    pub generations: Vec<Generation>,
    /// The moves to these generations, the last first.
    pub moves: Vec<Move>,
}

/// What a sweep keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retention {
    /// The shelves there are, each with what stays on it. Every other shelf goes.
    pub shelves: BTreeMap<Shelf, ShelfRetention>,
    /// After how many seconds a branch that nobody published to is let go.
    pub branch_seconds: u64,
}

/// What a sweep keeps on one shelf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfRetention {
    /// How many of the newest generations stay of each target.
    pub generations: u32,
    /// The branch that the others leave. It is never let go.
    pub main: String,
    /// Other branches that are not let go, however long ago somebody published to them.
    pub branches: BTreeSet<String>,
}

impl Retention {
    /// Whether the time of a branch is over that somebody last published to at `used`.
    pub fn lets_go(&self, shelf: &Shelf, branch: &str, used: Moment, now: Moment) -> bool {
        let is_over = u64::try_from(now.0.saturating_sub(used.0))
            .is_ok_and(|seconds| seconds >= self.branch_seconds);
        let stays = |kept: &ShelfRetention| kept.main == branch || kept.branches.contains(branch);
        is_over && !self.shelves.get(shelf).is_some_and(stays)
    }
}

/// What a sweep did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Swept {
    /// How many shelves were deleted with everything on them.
    pub shelves: u64,
    /// How many publications were given up.
    pub publications: u64,
    /// How many generations were deleted.
    pub generations: u64,
    /// The facts of how many files were deleted.
    pub facts: u64,
    /// The texts of how many files were deleted.
    pub texts: u64,
    /// How many vectors of definitions were deleted.
    pub vectors: u64,
}
