//! The key a scripted or ingested write carries, so that sending it again finds what it made.

use std::fmt;

use thiserror::Error;
use yw_domain::ids::{ItemId, MemberId};

/// The key a scripted or ingested note or hold carries: unique within its project, so a write
/// sent again with the same key answers the record the first one made instead of making another.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceKey(String);

/// Why a text is not a source key.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("a source key is one line of 1 to 200 characters with no spaces at either end")]
pub struct SourceKeyError;

impl SourceKey {
    /// The most characters a key has.
    pub const LONGEST: usize = 200;

    /// Parses a key: 1 to [`SourceKey::LONGEST`] characters, no control characters, and no
    /// whitespace at either end.
    ///
    /// # Errors
    /// [`SourceKeyError`] for any other text.
    pub fn parse(text: &str) -> Result<Self, SourceKeyError> {
        let ok = !text.is_empty()
            && text.chars().count() <= Self::LONGEST
            && text.trim() == text
            && !text.chars().any(char::is_control);
        if ok {
            Ok(Self(text.to_owned()))
        } else {
            Err(SourceKeyError)
        }
    }

    /// Gives a run question a key outside the range accepted by the public parser.
    pub(crate) fn for_run_question(member: MemberId, item: ItemId, run: &str, turn: u32) -> Self {
        let scope = Self::run_question_member_scope(member);
        Self(format!("{scope}{item}:{run}:{turn}"))
    }

    /// Prefix shared by the internal run question keys owned by this member.
    pub fn run_question_member_scope(member: MemberId) -> String {
        format!("\u{1f}run-question:{member}:")
    }

    /// The key.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SourceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests;
