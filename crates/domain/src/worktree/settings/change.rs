//! Whom a change of a pool takes a worktree from, and which runs it stands in the way of.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::super::{PoolId, WorktreeName};
use super::{PoolField, rules};
use crate::run::RunKey;
use crate::run::commands::{RunsInTheWay, WhyInTheWay};
use crate::text::plain_line;

/// What tells the worktrees of a pool from all others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolPlace {
    /// The pool, which its directory names however that is spelled.
    pub pool: PoolId,
    /// What the name of each worktree begins with.
    pub prefix: String,
    /// How many there are.
    pub count: u8,
}

impl PoolPlace {
    fn has(&self, name: &WorktreeName) -> bool {
        rules::names(&self.prefix, self.count).is_ok_and(|names| names.contains(name))
    }
}

/// What a change does to the worktrees of a checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolChange {
    /// Which they were; `None` where there was no pool.
    pub before: Option<PoolPlace>,
    /// Which they are after it.
    pub after: PoolPlace,
}

/// A worktree that a change would take from who holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldWorktree {
    /// The worktree.
    pub name: WorktreeName,
    /// The field that cannot be changed while it is held.
    pub field: PoolField,
    /// Who holds it, as the server or the machine says it, on one line.
    pub holder: String,
}

/// The worktrees that a change would take from who holds them, one at least.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "HeldFields")]
pub struct HeldWorktrees {
    worktrees: Vec<HeldWorktree>,
}

/// The held worktrees as they travel.
#[derive(Deserialize)]
struct HeldFields {
    worktrees: Vec<HeldWorktree>,
}

/// Why a list is not the held worktrees of a refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a change is refused for one held worktree at least")]
pub struct HeldWorktreesError;

impl HeldWorktrees {
    fn new(worktrees: Vec<HeldWorktree>) -> Result<Self, HeldWorktreesError> {
        if worktrees.is_empty() {
            Err(HeldWorktreesError)
        } else {
            Ok(Self { worktrees })
        }
    }

    /// The worktrees, in the order of their names.
    pub fn all(&self) -> &[HeldWorktree] {
        &self.worktrees
    }
}

impl TryFrom<HeldFields> for HeldWorktrees {
    type Error = HeldWorktreesError;

    fn try_from(fields: HeldFields) -> Result<Self, Self::Error> {
        Self::new(fields.worktrees)
    }
}

impl PoolChange {
    /// Whether it takes a worktree away, so that it has to be known who holds one. A pool that is new
    /// has none that anybody could hold.
    pub fn concerns_holders(&self) -> bool {
        self.before
            .as_ref()
            .is_some_and(|before| self.moves(before).is_some() || self.after.count < before.count)
    }

    /// Whether the pool has worktrees after it that it did not have, which are to be prepared.
    pub fn adds_worktrees(&self) -> bool {
        self.before
            .as_ref()
            .is_none_or(|before| self.moves(before).is_some() || self.after.count > before.count)
    }

    /// Whether no worktree of the pool as it was belongs to it any more.
    pub fn leaves_worktrees(&self) -> bool {
        let before = self.before.as_ref();
        before.is_some_and(|before| self.moves(before).is_some())
    }

    /// Whether nobody loses a worktree by it, where the `holders` hold these of the pool as it was, each
    /// told in words.
    ///
    /// # Errors
    /// Every worktree that somebody would lose.
    pub fn held_by(&self, holders: &BTreeMap<WorktreeName, String>) -> Result<(), HeldWorktrees> {
        let taken = holders.iter().filter_map(|(name, holder)| {
            Some(HeldWorktree {
                name: name.clone(),
                field: self.takes(name)?,
                holder: plain_line(holder),
            })
        });
        match HeldWorktrees::new(taken.collect()) {
            Ok(held) => Err(held),
            Err(HeldWorktreesError) => Ok(()),
        }
    }

    /// Whether the change is made beside the unfinished runs with trees of their `own`, asked for by a
    /// person who takes it that the ones they name in `despite` are in its way: the runs that are and
    /// were named. Where there is a pool every run works in it, so only a new one is in the way.
    ///
    /// # Errors
    /// Every run in the way, when one of them was not named.
    pub fn made_despite(
        &self,
        own: &BTreeSet<RunKey>,
        despite: &BTreeSet<RunKey>,
    ) -> Result<BTreeSet<RunKey>, RunsInTheWay> {
        let in_the_way = if self.before.is_none() {
            let own = own.iter();
            own.map(|run| (run.clone(), WhyInTheWay::OwnTree)).collect()
        } else {
            BTreeMap::new()
        };
        RunsInTheWay::unless_named(in_the_way, despite)
    }

    /// The field that takes every worktree of the pool as it was `before`, when one does.
    fn moves(&self, before: &PoolPlace) -> Option<PoolField> {
        if before.pool != self.after.pool {
            Some(PoolField::Root)
        } else if before.prefix != self.after.prefix {
            Some(PoolField::Prefix)
        } else {
            None
        }
    }

    /// The field that takes the worktree `name`, when one does. A smaller pool takes only those that it
    /// had until now.
    fn takes(&self, name: &WorktreeName) -> Option<PoolField> {
        let before = self.before.as_ref()?;
        self.moves(before)
            .or_else(|| (before.has(name) && !self.after.has(name)).then_some(PoolField::Count))
    }
}
