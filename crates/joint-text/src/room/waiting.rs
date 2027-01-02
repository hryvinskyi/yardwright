//! What the people in a room sent and is not stored yet.

use std::collections::BTreeSet;

use super::{GuestId, PersonId};
use crate::change::{ChangeRefused, Extent, TextChange};
use crate::text::{Damaged, Known, Writer};

/// What a change may have in it.
#[derive(Debug, Clone, Copy)]
pub(super) enum Brings {
    /// What its sender wrote.
    OwnWriting,
    /// Also what others wrote who are not known here.
    WhatIsMissing,
}

/// A change as it came.
#[derive(Debug)]
pub(super) struct Sent {
    pub(super) guest: GuestId,
    pub(super) person: PersonId,
    /// The number that its sender writes under.
    pub(super) writer: Writer,
    pub(super) brings: Brings,
    pub(super) change: Vec<u8>,
    /// How many changes they had sent with it.
    pub(super) count: u64,
}

/// A change that waits to be stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Unsaved {
    /// Who sent it.
    pub guest: GuestId,
    /// The person.
    pub person: PersonId,
    /// What of it is not stored; nothing when all of it is, and only its place in the count waits.
    pub change: Vec<u8>,
    /// How many changes they had sent with it.
    pub(super) count: u64,
    extent: Extent,
}

/// All of it.
pub(super) struct Waiting {
    /// What is in the text.
    unsaved: Vec<Unsaved>,
    /// What is being stored now.
    saving: Vec<Unsaved>,
    /// What is not in the text yet.
    held: Vec<Sent>,
    /// How far the text is stored.
    stored: Known,
}

impl Waiting {
    /// Nothing beyond what is `stored`.
    pub(super) const fn beyond(stored: Known) -> Self {
        Self {
            unsaved: Vec::new(),
            saving: Vec::new(),
            held: Vec::new(),
            stored,
        }
    }

    /// Whether anything in the text is not stored.
    pub(super) const fn is_any(&self) -> bool {
        !self.unsaved.is_empty() || !self.saving.is_empty()
    }

    fn all(&self) -> impl Iterator<Item = &Unsaved> {
        self.saving.iter().chain(&self.unsaved)
    }

    /// How many bytes wait for their turn to be stored.
    pub(super) fn bytes(&self) -> usize {
        let unsaved = self.unsaved.iter().map(|unsaved| unsaved.change.len());
        unsaved.chain(self.held()).sum()
    }

    /// How long each change is that is not in the text yet.
    pub(super) fn held(&self) -> impl Iterator<Item = usize> {
        self.held.iter().map(|sent| sent.change.len())
    }

    pub(super) fn hold(&mut self, sent: Sent) {
        self.held.push(sent);
    }

    pub(super) fn take_held(&mut self) -> Vec<Sent> {
        std::mem::take(&mut self.held)
    }

    /// Reads a change for what its sender can know of the text, of which `all` is here: what is stored and what
    /// they sent themself. Of the rest it is not certain that it stays.
    ///
    /// # Errors
    /// As [`TextChange::read`].
    pub(super) fn read(
        &self,
        change: Vec<u8>,
        from: GuestId,
        all: &Known,
    ) -> Result<TextChange, ChangeRefused> {
        if self.all().all(|unsaved| unsaved.guest == from) {
            return TextChange::read(change, all);
        }
        let mut known = self.stored.clone();
        let own = self.all().filter(|unsaved| unsaved.guest == from);
        for unsaved in own {
            known.take_in(&unsaved.extent.reached);
        }
        TextChange::read(change, &known)
    }

    /// Has a change wait that was put into the text, of which `new` was not in it and `before` was. Answers whether
    /// all of it is stored already, and nothing before it waits.
    ///
    /// # Errors
    /// [`Damaged`] when `new` is no change.
    pub(super) fn add(
        &mut self,
        (guest, person, count): (GuestId, PersonId, u64),
        change: TextChange,
        new: Option<Vec<u8>>,
        before: &Known,
    ) -> Result<bool, Damaged> {
        // What somebody else brought as well is not certain to be stored, so it waits for both of them.
        let was_there =
            |writer: &Writer| before.of(writer.number()) > self.stored_by(guest, *writer);
        let is_shared = change.writers().iter().any(was_there)
            || self.all().any(|unsaved| {
                unsaved.guest != guest && change.extent().removes_as(&unsaved.extent)
            });
        let waits = if is_shared {
            Some(change)
        } else {
            let read = new.map(|new| TextChange::read(new, before));
            read.transpose().map_err(|_| Damaged)?
        };
        if waits.is_none() && !self.all().any(|unsaved| unsaved.guest == guest) {
            return Ok(true);
        }
        let (change, extent) = waits.map(TextChange::into_parts).unwrap_or_default();
        self.unsaved.push(Unsaved {
            guest,
            person,
            change,
            count,
            extent,
        });
        Ok(false)
    }

    /// How far what the writer wrote is stored, or was sent by this one.
    fn stored_by(&self, guest: GuestId, writer: Writer) -> u32 {
        let own = self.all().filter(|unsaved| unsaved.guest == guest);
        let own = own.map(|unsaved| unsaved.extent.reached.of(writer.number()));
        own.fold(self.stored.of(writer.number()), u32::max)
    }

    pub(super) fn take_next(&mut self) -> Option<&[Unsaved]> {
        if !self.saving.is_empty() || self.unsaved.is_empty() {
            return None;
        }
        self.saving = std::mem::take(&mut self.unsaved);
        Some(&self.saving)
    }

    /// What was being stored and is stored now, without what these sent.
    pub(super) fn saved(&mut self, but: &BTreeSet<GuestId>) -> Vec<Unsaved> {
        let mut saved = std::mem::take(&mut self.saving);
        saved.retain(|unsaved| !but.contains(&unsaved.guest));
        for unsaved in &saved {
            self.stored.take_in(&unsaved.extent.reached);
        }
        saved
    }

    /// Somebody else stored this much.
    pub(super) fn stored(&mut self, known: &Known) {
        self.stored.take_in(known);
    }

    /// Forgets what these sent. As far as `stored` the text is stored.
    pub(super) fn forget(&mut self, refused: &BTreeSet<GuestId>, stored: Known) {
        self.unsaved
            .retain(|unsaved| !refused.contains(&unsaved.guest));
        self.held.retain(|sent| !refused.contains(&sent.guest));
        self.stored = stored;
    }

    /// The changes that are in the text and wait for their turn.
    pub(super) fn unsaved(&self) -> impl Iterator<Item = &[u8]> {
        let changes = self.unsaved.iter().map(|unsaved| unsaved.change.as_slice());
        changes.filter(|change| !change.is_empty())
    }
}
