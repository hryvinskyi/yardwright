//! A note on an item: what it says, how it got into the project, and who may change or delete it.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use super::error::ItemError;
use super::reaction::Reaction;
use super::values::controls_only;
use crate::event::{AuthoredNote, EventKind, NoteAdded, NoteReacted};
use crate::ids::{ItemId, MemberId, NoteId};
use crate::member::ExternalLogin;
use crate::text::string_value;

/// The text of a note on an item: 1 to 2000 characters after trimming, with no control
/// characters but line breaks and tabs.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct NoteText(String);

impl NoteText {
    /// The most characters a note holds.
    pub const LONGEST: usize = 2000;

    /// Parses a note, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`ItemError::Note`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        let text = text.trim();
        if !text.is_empty()
            && text.chars().count() <= Self::LONGEST
            && controls_only(text, &['\n', '\t'])
        {
            Ok(Self(text.to_owned()))
        } else {
            Err(ItemError::Note)
        }
    }
}

string_value!(NoteText, ItemError);

/// A note written on an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// Its id.
    pub id: NoteId,
    /// The item.
    pub item: ItemId,
    /// What it says.
    pub text: NoteText,
    /// Its author.
    pub by: MemberId,
    /// When it was written.
    pub at: OffsetDateTime,
    /// When its author last changed what it says; `None` while it says what was first written.
    pub edited_at: Option<OffsetDateTime>,
    /// Whether it is also posted on the item's issue in the tracker.
    pub publish: bool,
    /// The login it was written under on the tracker, when its writer there is no member: its
    /// author is then the member who reads the tracker for the project.
    pub tracker_author: Option<ExternalLogin>,
}

/// How a note got into the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteOrigin {
    /// A member wrote it, from a page, a terminal or an agent of theirs.
    ByHand,
    /// It was read from the tracker: a comment on the item's issue, or what the board shows.
    FromTracker,
    /// A program recorded it under a key, by which it finds the note again.
    ByKey,
}

/// Why a note is not changed or deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum NoteRefused {
    /// Another member wrote it.
    #[error("only the author of a note changes or deletes it")]
    NotYours,
    /// It stays as it is, whoever asks.
    #[error(transparent)]
    Stays(#[from] StaysBecause),
    /// It no longer says what its author read before they changed it.
    #[error("the note was changed after you opened it: read it again, then change it")]
    EditedMeanwhile,
}

/// Why not even its author changes or deletes a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum StaysBecause {
    /// It is posted on the item's issue too, and the two would differ.
    #[error(
        "the note is also a comment on the item's issue, which yw does not change: write another note"
    )]
    Published,
    /// It was read from the tracker.
    #[error("the note was read from the tracker: change it there")]
    FromTracker,
    /// A program that recorded it reads it again.
    #[error("a program recorded the note and reads it again, so it stays as it is")]
    Recorded,
}

impl Note {
    /// Whether `member` may change or delete the note, which has this `origin`.
    pub fn may_change(&self, member: MemberId, origin: NoteOrigin) -> bool {
        self.allow(member, origin).is_ok()
    }

    /// Changes what the note says to `text`, as `by`. With `only_from`, the text the change was
    /// made from, a note that says something else by now stays as it is. Answers the event, or
    /// `None` when the note says so already.
    ///
    /// # Errors
    /// [`NoteRefused::NotYours`] for another member's note; [`NoteRefused::Stays`] for one that is
    /// posted on the item's issue, was read from the tracker or was recorded by a program;
    /// [`NoteRefused::EditedMeanwhile`] when it no longer says `only_from`.
    pub fn change(
        &mut self,
        by: MemberId,
        origin: NoteOrigin,
        only_from: Option<&NoteText>,
        text: NoteText,
        now: OffsetDateTime,
    ) -> Result<Option<EventKind>, NoteRefused> {
        self.allow(by, origin)?;
        if self.text == text {
            return Ok(None);
        }
        if only_from.is_some_and(|read| *read != self.text) {
            return Err(NoteRefused::EditedMeanwhile);
        }
        self.text = text;
        self.edited_at = Some(now);
        Ok(Some(EventKind::NoteChanged(self.authored())))
    }

    /// The event of deleting the note, as `by`.
    ///
    /// # Errors
    /// [`NoteRefused::NotYours`] and [`NoteRefused::Stays`], as [`Note::change`] refuses.
    pub fn remove(&self, by: MemberId, origin: NoteOrigin) -> Result<EventKind, NoteRefused> {
        self.allow(by, origin)?;
        Ok(EventKind::NoteRemoved(self.authored()))
    }

    /// The event of `by` giving the note `reaction`, or taking it back when it is not `given`. Every
    /// member reacts to every note, also to one that stays as it is.
    pub const fn reacted(&self, by: MemberId, reaction: Reaction, given: bool) -> EventKind {
        EventKind::NoteReacted(NoteReacted {
            item: self.item,
            note: self.id,
            by,
            reaction,
            given,
        })
    }

    /// The event of writing the note.
    pub(super) const fn added(&self, from_tracker: bool) -> EventKind {
        EventKind::NoteAdded(NoteAdded {
            item: self.item,
            note: self.id,
            by: self.by,
            publish: self.publish,
            from_tracker,
        })
    }

    fn allow(&self, by: MemberId, origin: NoteOrigin) -> Result<(), NoteRefused> {
        if by != self.by {
            return Err(NoteRefused::NotYours);
        }
        match origin {
            NoteOrigin::FromTracker => Err(StaysBecause::FromTracker.into()),
            NoteOrigin::ByKey => Err(StaysBecause::Recorded.into()),
            NoteOrigin::ByHand if self.publish => Err(StaysBecause::Published.into()),
            NoteOrigin::ByHand => Ok(()),
        }
    }

    const fn authored(&self) -> AuthoredNote {
        AuthoredNote {
            item: self.item,
            note: self.id,
            by: self.by,
        }
    }
}

#[cfg(test)]
#[path = "note_tests.rs"]
mod tests;
