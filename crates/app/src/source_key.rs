//! The key a write carries, so that sending it again finds what it made: one a script or the ingest
//! gives, or the one of a member's sending.

use std::fmt;

use thiserror::Error;
use yw_domain::ids::{ItemId, MemberId, ThreadId};
use yw_domain::item::{NoteOrigin, SendingKey};

/// What the key of a note made of a comment on the tracker starts with.
const TRACKER_COMMENT: &str = "gh-comment:";
/// What the key of a note about a value the tracker's board shows starts with.
const BOARD_VALUE: &str = "board-row:";
/// What the key of something a member sent by hand starts with.
const SENDING: &str = "sending:";

/// The key a note, a hold, an item, a conversation or a message in one was written under: unique among
/// its kind within its project, so a write sent again with the same key answers the record the first one
/// made instead of making another.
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

    /// The key of the note that the comment of this id on the tracker becomes.
    pub(crate) fn of_tracker_comment(comment: u64) -> Self {
        Self(format!("{TRACKER_COMMENT}{comment}"))
    }

    /// The key of the note saying that the project does not list the value the tracker's board shows
    /// in this field of the item.
    pub(crate) fn of_board_value(item: ItemId, field: &str) -> Self {
        Self(format!("{BOARD_VALUE}{item}:{field}"))
    }

    /// The key of a note or a hold that `member` sent to `item` under a key of the sending.
    pub(crate) fn of_sending(member: MemberId, item: ItemId, key: &SendingKey) -> Self {
        let scope = Self::sending_member_scope(member);
        Self(format!("{scope}{item}:{key}"))
    }

    /// What the key of everything `member` sent under a key of the sending starts with.
    pub(crate) fn sending_member_scope(member: MemberId) -> String {
        format!("{SENDING}{member}:")
    }

    /// The key of an item that `member` created under a key of the sending.
    pub(crate) fn of_new_item(member: MemberId, key: &SendingKey) -> Self {
        Self(format!("{SENDING}{member}:new:{key}"))
    }

    /// The key of a conversation that `member` started under a key of the sending.
    pub(crate) fn of_new_thread(member: MemberId, key: &SendingKey) -> Self {
        Self(format!("{SENDING}{member}:thread:{key}"))
    }

    /// The key of a message that `member` sent to `thread` under a key of the sending.
    pub(crate) fn of_reply(member: MemberId, thread: ThreadId, key: &SendingKey) -> Self {
        Self(format!("{SENDING}{member}:message:{thread}:{key}"))
    }

    /// Whether what this key was given to was sent by a member's own hand. No script gives such a
    /// key.
    pub(crate) fn is_of_sending(&self) -> bool {
        self.0.starts_with(SENDING)
    }

    /// How what was written under this key got into the project.
    pub fn origin(&self) -> NoteOrigin {
        if self.is_of_sending() {
            NoteOrigin::ByHand
        } else if [TRACKER_COMMENT, BOARD_VALUE]
            .iter()
            .any(|kind| self.0.starts_with(kind))
        {
            NoteOrigin::FromTracker
        } else {
            NoteOrigin::ByKey
        }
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
