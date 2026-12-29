//! What a person wants a pool to be: as they typed it, and as it holds together.

use serde::{Deserialize, Serialize};

use super::rules;
use super::{PoolFault, PoolField, PoolFieldRefused};

/// A pool as it was typed, every field of it. `None` is a field in which nothing is typed: its key is not
/// to be in the file, or it stays as it is where the form was not shown what the file says.
///
/// Each field has to be named, also one with nothing in it: a page that knows fewer of them would take
/// the others out of the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolDraft {
    /// How many worktrees there are to be.
    pub count: i64,
    /// The command that makes a missing worktree ready.
    #[serde(deserialize_with = "Option::deserialize")]
    pub prepare: Option<String>,
    /// The command that brings a reused worktree back to its base.
    #[serde(deserialize_with = "Option::deserialize")]
    pub reset: Option<String>,
    /// The command that stops what a free worktree left running.
    #[serde(deserialize_with = "Option::deserialize")]
    pub idle: Option<String>,
    /// How long a worktree is free before that.
    #[serde(deserialize_with = "Option::deserialize")]
    pub idle_after: Option<String>,
    /// The directory the worktrees live in.
    #[serde(deserialize_with = "Option::deserialize")]
    pub root: Option<String>,
    /// What the name of each begins with.
    #[serde(deserialize_with = "Option::deserialize")]
    pub prefix: Option<String>,
    /// What a worktree is reset to.
    #[serde(deserialize_with = "Option::deserialize")]
    pub base: Option<String>,
}

/// A pool that is wanted. What is typed holds together by itself; whether a field can have nothing typed
/// in it, and where its directory lies, is for whoever has the file to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedPool {
    count: u8,
    prepare: Option<String>,
    reset: Option<String>,
    idle: Option<String>,
    idle_after: Option<String>,
    root: Option<String>,
    prefix: Option<String>,
    base: Option<String>,
}

impl WantedPool {
    /// How many worktrees there are to be.
    pub const fn count(&self) -> u8 {
        self.count
    }

    /// What is typed in `field`; `None` where nothing is, and for the count, which is no text.
    pub fn text(&self, field: PoolField) -> Option<&str> {
        match field {
            PoolField::Count => None,
            PoolField::Prepare => self.prepare.as_deref(),
            PoolField::Reset => self.reset.as_deref(),
            PoolField::Idle => self.idle.as_deref(),
            PoolField::IdleAfter => self.idle_after.as_deref(),
            PoolField::Root => self.root.as_deref(),
            PoolField::Prefix => self.prefix.as_deref(),
            PoolField::Base => self.base.as_deref(),
        }
    }
}

/// The `text` typed into `field`, once it fits the form and keeps the `rule` of the field.
fn typed(
    field: PoolField,
    text: Option<&String>,
    rule: impl FnOnce(&str) -> Result<(), PoolFault>,
) -> Result<Option<String>, PoolFieldRefused> {
    let Some(text) = text else {
        return Ok(None);
    };
    rules::fits_the_form(field, text)
        .and_then(|()| rule(text))
        .map_err(|why| field.refused(why))?;
    Ok(Some(text.clone()))
}

impl PoolDraft {
    /// What it describes.
    ///
    /// # Errors
    /// [`PoolFieldRefused`] for the first thing that cannot be so on any machine.
    pub fn parse(&self) -> Result<WantedPool, PoolFieldRefused> {
        use PoolField::{Base, Count, Idle, IdleAfter, Prefix, Prepare, Reset, Root};
        let count = rules::count(self.count).map_err(|why| Count.refused(why))?;
        let makes_names = |prefix: &str| rules::names(prefix, count).map(drop);
        let is_time = |text: &str| rules::idle_after(text).map(drop);
        Ok(WantedPool {
            count,
            prepare: typed(Prepare, self.prepare.as_ref(), rules::command)?,
            reset: typed(Reset, self.reset.as_ref(), rules::command)?,
            idle: typed(Idle, self.idle.as_ref(), rules::command)?,
            idle_after: typed(IdleAfter, self.idle_after.as_ref(), is_time)?,
            root: typed(Root, self.root.as_ref(), rules::root)?,
            prefix: typed(Prefix, self.prefix.as_ref(), makes_names)?,
            base: typed(Base, self.base.as_ref(), rules::base)?,
        })
    }
}
