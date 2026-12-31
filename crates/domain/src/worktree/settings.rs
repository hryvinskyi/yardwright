//! What declares a pool of worktrees on a machine, as far as the person whose machine it is reads and
//! changes it from the browser.

mod change;
mod field;
pub mod rules;
#[cfg(test)]
mod tests;
mod wanted;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::item::SendingKey;
use crate::run::commands::RunsInTheWay;
use crate::run::machine_want::MachineWant;
use crate::settings::format_duration;
use crate::text::{is_sha256, string_value};

pub use change::{HeldWorktree, HeldWorktrees, HeldWorktreesError, PoolChange, PoolPlace};
pub use field::{PoolFault, PoolField, PoolFieldRefused};
pub use wanted::{PoolDraft, WantedPool};

/// What the file says under a key that a form shows as one text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StandingField {
    /// This text.
    Is(String),
    /// Something that is beyond the bounds of the form. It is shown and changed in the file alone.
    InFile,
}

impl StandingField {
    /// How the form shows the `text` that the file has for `field`.
    pub fn of(field: PoolField, text: String) -> Self {
        rules::fits_the_form(field, &text).map_or(Self::InFile, |()| Self::Is(text))
    }

    /// Whether it is shown and changed in the file alone.
    pub const fn is_in_file(&self) -> bool {
        matches!(self, Self::InFile)
    }
}

/// The fields of a pool as its file says them; `None` for a key that is not there, where what holds by
/// default does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolFields {
    /// How many worktrees there are.
    pub count: u8,
    /// The command that makes a missing worktree ready.
    pub prepare: StandingField,
    /// The command that brings a reused worktree back to its base.
    pub reset: StandingField,
    /// The command that stops what a free worktree left running.
    pub idle: Option<StandingField>,
    /// How long a worktree is free before that.
    pub idle_after: Option<StandingField>,
    /// The directory the worktrees live in.
    pub root: Option<StandingField>,
    /// What the name of each begins with.
    pub prefix: Option<StandingField>,
    /// What a worktree is reset to.
    pub base: Option<StandingField>,
}

/// What a file says of a pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoolSays {
    /// That there is none, or there is no file.
    None,
    /// These fields.
    Fields(PoolFields),
}

/// What holds where a pool has no key for it. Nothing is stopped in a pool that has no `idle`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolDefaults {
    /// The directory; `None` where the checkout has no name to put one beside, so that it has to be typed.
    pub root: Option<String>,
    /// What a name begins with.
    pub prefix: String,
    /// What a worktree is reset to.
    pub base: String,
    /// How long a worktree is free before its environment is stopped.
    pub idle_after: String,
}

impl PoolDefaults {
    /// Those of a checkout whose worktrees live in `root` by default.
    pub fn with_root(root: Option<String>) -> Self {
        Self {
            root,
            prefix: rules::PREFIX.to_owned(),
            base: rules::BASE.to_owned(),
            idle_after: format_duration(rules::IDLE_AFTER),
        }
    }
}

/// Tells whether a pool is still the one that a person was shown, or whether there is still none: the
/// SHA-256 of all that its file says of it, in 64 lowercase hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PoolDigest(String);

/// Why a text is no digest of a pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a digest of a pool is 64 lowercase hexadecimal digits")]
pub struct PoolDigestError;

impl PoolDigest {
    /// Parses a digest.
    ///
    /// # Errors
    /// [`PoolDigestError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, PoolDigestError> {
        if is_sha256(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(PoolDigestError)
        }
    }
}

string_value!(PoolDigest, PoolDigestError);

/// How far the worktrees of a pool are, on the machine that lends them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolWorktrees {
    /// How many of them were prepared and are not set aside.
    pub ready: u8,
    /// Whether the machine makes others ready now, or is about to.
    pub preparing: bool,
}

/// The pool of a checkout as it stands, with what a person needs to change it or to make one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingPool {
    /// What the file says.
    pub says: PoolSays,
    /// What holds where it says nothing.
    pub defaults: PoolDefaults,
    /// What tells whether it is still this one.
    pub digest: PoolDigest,
    /// The changes that the machine made last for whoever asked in the browser, by the key of each and the
    /// newest at the end.
    pub made: Vec<SendingKey>,
    /// How far its worktrees are; `None` where there is no pool.
    pub worktrees: Option<PoolWorktrees>,
    /// The directory in which the worktrees of the pool as it was are left, in the answer to the change
    /// that left them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_in: Option<String>,
}

/// Why a machine that takes such asks shows no pool, and does not say that there is none either.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoolClosed {
    /// The file cannot be used as it is. Only the machine's own terminal says why, as that quotes it.
    Unusable,
}

/// Why a machine did not change its pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoolRefusal {
    /// It is no longer the one the person was shown. This is how it stands.
    Changed(Box<StandingPool>),
    /// This cannot be so.
    Field(PoolFieldRefused),
    /// The change takes these worktrees from who holds them.
    Held(HeldWorktrees),
    /// The change stands in the way of these runs, and the person did not name them all.
    RunsAtWork(RunsInTheWay),
    /// The file is a link, which yw does not write through.
    Linked,
    /// The file could not be written. Only the machine's own terminal says why.
    NotWritten,
}

/// What is asked of a machine about the pool of a checkout.
pub type PoolWant = MachineWant<PoolDigest, PoolDraft>;

/// What the machine answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoolAnswer {
    /// The pool is this now: as it was, or as it was asked to be.
    Stands(Box<StandingPool>),
    /// There is nothing to show or change.
    Closed(PoolClosed),
    /// Nothing was changed, and why.
    Refused(PoolRefusal),
}
