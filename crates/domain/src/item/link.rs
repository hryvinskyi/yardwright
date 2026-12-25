//! Typed relations between two items.

use std::fmt;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::ChangeReason;
use super::error::ItemError;
use crate::event::{EventKind, Unlinked};
use crate::ids::{ItemId, MemberId};

/// How one item relates to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    /// The same work: the newer item is dropped into the older.
    Same,
    /// Work that follows from the other item.
    FollowUp,
    /// Related work beside the other item.
    Sibling,
    /// The same work in another repository.
    Twin,
    /// Found while working on the other item.
    FoundAt,
    /// Looks alike, and is not the same work.
    Differs,
}

impl LinkKind {
    /// Every kind, in a fixed order.
    pub const ALL: [Self; 6] = [
        Self::Same,
        Self::FollowUp,
        Self::Sibling,
        Self::Twin,
        Self::FoundAt,
        Self::Differs,
    ];

    /// The stable name (`same`, `follow_up`, …).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Same => "same",
            Self::FollowUp => "follow_up",
            Self::Sibling => "sibling",
            Self::Twin => "twin",
            Self::FoundAt => "found_at",
            Self::Differs => "differs",
        }
    }

    /// Parses a kind by its stable name.
    ///
    /// # Errors
    /// [`ItemError::LinkKind`] for any other text.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == text)
            .ok_or(ItemError::LinkKind)
    }

    /// Whether linking two items this way drops the newer one into the older.
    pub(super) const fn drops_newer(self) -> bool {
        match self {
            Self::Same => true,
            Self::FollowUp | Self::Sibling | Self::Twin | Self::FoundAt | Self::Differs => false,
        }
    }

    /// Whether a link of this kind may be taken back. A `same` link closed one of the two items,
    /// which stays closed, so what says why stays too.
    pub const fn may_be_removed(self) -> bool {
        match self {
            Self::Same => false,
            Self::FollowUp | Self::Sibling | Self::Twin | Self::FoundAt | Self::Differs => true,
        }
    }

    /// Whether answering it for a pair answers it for the pair the other way round.
    const fn is_symmetric(self) -> bool {
        match self {
            Self::Differs => true,
            Self::Same | Self::FollowUp | Self::Sibling | Self::Twin | Self::FoundAt => false,
        }
    }
}

/// How a new item relates to an open item found similar to it, as the member creating it answers.
/// Every answer but [`SimilarAnswer::Same`] is stored as a link of the new item to the other;
/// `same` means the work exists already, so nothing is created.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimilarAnswer {
    /// The same work.
    Same,
    /// Work that follows from the other item.
    FollowUp,
    /// Related work beside the other item.
    Sibling,
    /// The same work in another repository.
    Twin,
    /// Looks alike, and is not the same work.
    Differs,
}

impl SimilarAnswer {
    /// Every answer, in a fixed order.
    pub const ALL: [Self; 5] = [
        Self::Same,
        Self::FollowUp,
        Self::Sibling,
        Self::Twin,
        Self::Differs,
    ];

    /// The stable name (`same`, `follow_up`, …).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Same => "same",
            Self::FollowUp => "follow_up",
            Self::Sibling => "sibling",
            Self::Twin => "twin",
            Self::Differs => "differs",
        }
    }

    /// Parses an answer by its stable name.
    ///
    /// # Errors
    /// [`ItemError::SimilarAnswer`] for any other text, `found_at` included: an item found while
    /// working on another is linked so with a link of its own, not answered.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        Self::ALL
            .into_iter()
            .find(|answer| answer.as_str() == text)
            .ok_or(ItemError::SimilarAnswer)
    }

    /// The link the answer stores, `None` for `same`, which stores nothing.
    pub const fn link(self) -> Option<LinkKind> {
        match self {
            Self::Same => None,
            Self::FollowUp => Some(LinkKind::FollowUp),
            Self::Sibling => Some(LinkKind::Sibling),
            Self::Twin => Some(LinkKind::Twin),
            Self::Differs => Some(LinkKind::Differs),
        }
    }
}

impl fmt::Display for SimilarAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Display for LinkKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A relation from one item to another, recorded by a member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The item it was recorded on.
    pub from: ItemId,
    /// The item it points to.
    pub to: ItemId,
    /// How they relate.
    pub kind: LinkKind,
    /// The member who recorded it.
    pub by: MemberId,
    /// When.
    pub at: OffsetDateTime,
}

impl Link {
    /// Takes the link back, by `by` for `reason`, and answers the event of it.
    ///
    /// # Errors
    /// [`ItemError::LinkStays`] for a kind that may not be taken back.
    pub fn take_back(&self, by: MemberId, reason: ChangeReason) -> Result<EventKind, ItemError> {
        if !self.kind.may_be_removed() {
            return Err(ItemError::LinkStays);
        }
        Ok(EventKind::Unlinked(Unlinked {
            from: self.from,
            to: self.to,
            kind: self.kind,
            by,
            reason,
        }))
    }

    /// Whether the link answers how `from` relates to `to`: a link from one to the other does,
    /// and a `differs` link answers the pair both ways.
    pub fn answers(&self, from: ItemId, to: ItemId) -> bool {
        (self.from, self.to) == (from, to)
            || (self.kind.is_symmetric() && (self.to, self.from) == (from, to))
    }
}
