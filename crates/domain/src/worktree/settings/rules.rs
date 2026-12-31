//! The rules for the fields of a pool, whoever declares it, and the narrower bounds of what a form
//! shows. Where on the disk a directory lies is for whoever has the disk to say.

use time::Duration;

use super::super::WorktreeName;
use super::{PoolFault, PoolField};
use crate::settings::parse_duration;

/// The most worktrees of a pool.
pub const MAX_COUNT: u8 = 32;

/// The longest text that a form shows, in bytes.
pub const MAX_BYTES: usize = 1000;

/// What the name of a worktree begins with by default.
pub const PREFIX: &str = "worktree";

/// What a worktree is reset to by default.
pub const BASE: &str = "origin/main";

/// How long a worktree is free by default before its environment is stopped.
pub const IDLE_AFTER: Duration = Duration::minutes(30);

/// How many worktrees a pool of `count` has.
///
/// # Errors
/// [`PoolFault::Range`] when no pool has so many.
pub fn count(count: i64) -> Result<u8, PoolFault> {
    u8::try_from(count)
        .ok()
        .filter(|count| (1..=MAX_COUNT).contains(count))
        .ok_or(PoolFault::Range)
}

/// The names of `count` worktrees, in order: `prefix` with a number from 1 on.
///
/// # Errors
/// [`PoolFault::NoNames`] when one of them is no name.
pub fn names(prefix: &str, count: u8) -> Result<Vec<WorktreeName>, PoolFault> {
    (1..=count)
        .map(|number| WorktreeName::parse(&format!("{prefix}{number}")))
        .collect::<Result<_, _>>()
        .map_err(|_| PoolFault::NoNames)
}

/// Whether `text` can be a command of a pool.
///
/// # Errors
/// [`PoolFault::Empty`] when it runs nothing.
pub fn command(text: &str) -> Result<(), PoolFault> {
    says_something(text)
}

/// Whether `text` can name the directory of a pool.
///
/// # Errors
/// [`PoolFault::Empty`] when it names none.
pub fn root(text: &str) -> Result<(), PoolFault> {
    says_something(text)
}

/// Whether a worktree can be reset to `text`.
///
/// # Errors
/// [`PoolFault::NoRef`] when that is an option or no single word.
pub fn base(text: &str) -> Result<(), PoolFault> {
    let is_ref =
        !text.is_empty() && !text.starts_with('-') && !text.chars().any(char::is_whitespace);
    is_ref.then_some(()).ok_or(PoolFault::NoRef)
}

/// The time above zero that `text` says.
///
/// # Errors
/// [`PoolFault::NoDuration`] when it says none.
pub fn idle_after(text: &str) -> Result<Duration, PoolFault> {
    parse_duration(text)
        .ok()
        .filter(|duration| duration.is_positive())
        .ok_or(PoolFault::NoDuration)
}

/// Whether a form shows the `text` of `field`. One that says nothing is not shown, since a page cannot
/// tell it from a key that is not there.
pub(super) fn fits_the_form(field: PoolField, text: &str) -> Result<(), PoolFault> {
    says_something(text)?;
    let has_lines = match field {
        PoolField::Prepare | PoolField::Reset | PoolField::Idle => true,
        PoolField::Count
        | PoolField::IdleAfter
        | PoolField::Root
        | PoolField::Prefix
        | PoolField::Base => false,
    };
    if text.len() > MAX_BYTES {
        Err(PoolFault::Long)
    } else if text
        .chars()
        .any(|c| c.is_control() && !(has_lines && c == '\n'))
    {
        Err(PoolFault::Character)
    } else {
        Ok(())
    }
}

fn says_something(text: &str) -> Result<(), PoolFault> {
    if text.trim().is_empty() {
        Err(PoolFault::Empty)
    } else {
        Ok(())
    }
}
