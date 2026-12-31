//! Which field of a pool something is said of, and which rule it breaks, so that a page can say it
//! beside that field.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A field of a pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoolField {
    /// How many worktrees there are.
    Count,
    /// The command that makes a missing worktree ready.
    Prepare,
    /// The command that brings a reused worktree back to its base.
    Reset,
    /// The command that stops what a free worktree left running.
    Idle,
    /// How long a worktree is free before that.
    IdleAfter,
    /// The directory the worktrees live in.
    Root,
    /// What the name of each begins with.
    Prefix,
    /// What a worktree is reset to.
    Base,
}

impl PoolField {
    /// Every field.
    pub const ALL: [Self; 8] = [
        Self::Count,
        Self::Prepare,
        Self::Reset,
        Self::Idle,
        Self::IdleAfter,
        Self::Root,
        Self::Prefix,
        Self::Base,
    ];

    /// Its key in the file of the pool, which is its name wherever it is told.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::Prepare => "prepare",
            Self::Reset => "reset",
            Self::Idle => "idle",
            Self::IdleAfter => "idle_after",
            Self::Root => "root",
            Self::Prefix => "prefix",
            Self::Base => "base",
        }
    }

    /// Whether there is no pool without it.
    pub const fn is_required(self) -> bool {
        match self {
            Self::Count | Self::Prepare | Self::Reset => true,
            Self::Idle | Self::IdleAfter | Self::Root | Self::Prefix | Self::Base => false,
        }
    }

    /// The refusal of it for this reason.
    pub const fn refused(self, why: PoolFault) -> PoolFieldRefused {
        PoolFieldRefused { field: self, why }
    }
}

/// The rule that a field breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoolFault {
    /// It says nothing.
    #[error("it is empty")]
    Empty,
    /// It is longer than it may be.
    #[error("it is too long")]
    Long,
    /// It has a character that cannot stand there.
    #[error("it has a character that cannot stand there")]
    Character,
    /// No pool has so many worktrees, or so few.
    #[error("a pool has 1 to {} worktrees", super::rules::MAX_COUNT)]
    Range,
    /// With a number after it, it is not the name of a worktree.
    #[error("it does not make names of worktrees")]
    NoNames,
    /// It is no time above zero.
    #[error("it is no duration like '30m'")]
    NoDuration,
    /// No worktree can be reset to it.
    #[error("it is no ref a worktree can be reset to")]
    NoRef,
    /// The worktrees would live inside the checkout.
    #[error("it is the checkout or lies inside it")]
    InsideCheckout,
    /// The checkout would live among the worktrees.
    #[error("the checkout lies inside it")]
    AroundCheckout,
    /// The directory above it is not there.
    #[error("the directory above it is not there")]
    NoParent,
    /// It cannot be made, or it is there and takes nothing new.
    #[error("nothing can be written there")]
    NotWritable,
    /// Only the file changes it.
    #[error("the file sets it in a way in which it is changed there alone")]
    InFile,
}

/// A field that cannot be as it was wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
#[error("{}: {why}", .field.as_str())]
pub struct PoolFieldRefused {
    /// The field.
    pub field: PoolField,
    /// Why not.
    pub why: PoolFault,
}
