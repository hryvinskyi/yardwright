//! The people who have one text open, and what each of them is told.
//!
//! What somebody sends is put into the text here at once, and goes to the others when it is stored: what they see
//! is never taken back.

use std::collections::{BTreeMap, BTreeSet};

use crate::change::{ChangeRefused, TextChange};
use crate::message::Message;
use crate::presence::{Presence, told};
use crate::text::{Damaged, JointText, Known, Writer};

/// The longest text, in bytes, that somebody may make longer.
pub const MOST_TEXT: usize = 1024 * 1024;

/// How many bytes of changes may wait to be stored.
pub const MOST_UNSAVED: usize = 2 * 1024 * 1024;

/// One opening of the text by one program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GuestId(pub u64);

/// A person, who can have the text open more than once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PersonId(pub u64);

/// Who opens the text.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrival {
    /// This opening.
    pub guest: GuestId,
    /// The person.
    pub person: PersonId,
    /// The number that their program writes under.
    pub writer: Writer,
    /// How far they know the text.
    pub known: Known,
}

/// Why somebody has the text open no more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    /// They sent a change that is not put into the text.
    Refused(ChangeRefused),
    /// What they sent is no message.
    Malformed,
    /// They write under the number of somebody else, or bring what that one wrote.
    WriterTaken,
    /// The same person opened the text again under the same number.
    Replaced,
    /// The text would be too long.
    TooLong,
    /// Too much waits to be stored.
    Busy,
    /// What they wrote may not be stored.
    MayNotWrite,
}

/// What is to be done for the people in the room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    /// Somebody gets a message.
    Send(GuestId, Message),
    /// So many changes of theirs are stored, counted from when they opened the text.
    Kept(GuestId, u64),
    /// They are in the room no more, and have to be told why.
    Leaves(GuestId, Left),
    /// Who is in the room is not as it was.
    People,
}

/// A change that waits to be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsaved {
    /// Who sent it.
    pub guest: GuestId,
    /// The person.
    pub person: PersonId,
    /// What was new in it.
    pub change: Vec<u8>,
    /// How many changes they had sent with it.
    count: u64,
}

#[derive(Debug)]
struct Guest {
    person: PersonId,
    writer: Writer,
    presence: Option<Presence>,
    sent: u64,
}

/// A text and the people who have it open.
pub struct Room {
    text: JointText,
    guests: BTreeMap<GuestId, Guest>,
    /// Those who wait until what the others sent is stored.
    arriving: Vec<Arrival>,
    unsaved: Vec<Unsaved>,
    /// What is being stored now.
    saving: Vec<Unsaved>,
}

impl Room {
    /// A room in which nobody is yet.
    pub const fn new(text: JointText) -> Self {
        Self {
            text,
            guests: BTreeMap::new(),
            arriving: Vec::new(),
            unsaved: Vec::new(),
            saving: Vec::new(),
        }
    }

    /// Lets somebody in, as soon as everything that is in the text is stored.
    ///
    /// # Errors
    /// [`Damaged`] when the room has to be made anew.
    pub fn arrive(&mut self, arrival: Arrival) -> Result<Vec<Out>, Damaged> {
        self.arriving.push(arrival);
        self.let_in()
    }

    fn let_in(&mut self) -> Result<Vec<Out>, Damaged> {
        let mut out = Vec::new();
        if !self.has_stored_all() {
            return Ok(out);
        }
        for arrival in std::mem::take(&mut self.arriving) {
            let (id, writer) = (arrival.guest, arrival.writer);
            let same = self.guests.iter().find(|(_, guest)| guest.writer == writer);
            if let Some((other, guest)) = same {
                if guest.person != arrival.person {
                    out.push(Out::Leaves(id, Left::WriterTaken));
                    continue;
                }
                let other = *other;
                out.push(Out::Leaves(other, Left::Replaced));
                out.extend(self.leave(other));
            }
            let missing = self.text.since(&arrival.known)?;
            let known = self.text.known()?.bytes();
            out.push(Out::Send(id, Message::Missing(missing)));
            out.push(Out::Send(id, Message::AskMissing(known)));
            out.extend(self.presences().map(|presences| Out::Send(id, presences)));
            let guest = Guest {
                person: arrival.person,
                writer,
                presence: None,
                sent: 0,
            };
            self.guests.insert(id, guest);
            out.push(Out::People);
        }
        Ok(out)
    }

    /// Takes a message of somebody in the room. Whoever is told to leave is not in it any more.
    ///
    /// # Errors
    /// [`Damaged`] when the room has to be made anew.
    pub fn take(&mut self, from: GuestId, message: Message) -> Result<Vec<Out>, Damaged> {
        let Some(guest) = self.guests.get_mut(&from) else {
            return Ok(Vec::new());
        };
        let taken = match message {
            Message::AskMissing(known) => match Known::read(&known) {
                Ok(known) => {
                    let missing = Message::Missing(self.text.since(&known)?);
                    return Ok(vec![Out::Send(from, missing)]);
                }
                Err(Damaged) => Err(Left::Malformed),
            },
            Message::AskPresence => {
                let presences = self.presences();
                let out = presences.map(|presences| Out::Send(from, presences));
                return Ok(out.into_iter().collect());
            }
            Message::Presence(said) => match Presence::read(&said, guest.writer) {
                Ok(new) => {
                    let last = guest.presence.as_ref();
                    if last.is_some_and(|last| !new.is_after(last)) {
                        return Ok(Vec::new());
                    }
                    let message = Message::Presence(told([(guest.writer, &new)].into_iter()));
                    guest.presence = Some(new);
                    return Ok(self.to_all_but(Some(from), &message));
                }
                Err(_) => Err(Left::Malformed),
            },
            Message::Missing(change) => self.put(from, change, Brings::WhatIsMissing)?,
            Message::Change(change) => self.put(from, change, Brings::OwnWriting)?,
        };
        Ok(match taken {
            Ok(out) => out,
            Err(left) => self.sent_away(from, left),
        })
    }

    fn put(
        &mut self,
        from: GuestId,
        change: Vec<u8>,
        brings: Brings,
    ) -> Result<Result<Vec<Out>, Left>, Damaged> {
        let change = match TextChange::read(change, &self.text.known()?) {
            Ok(change) => change,
            Err(refused) => return Ok(Err(Left::Refused(refused))),
        };
        let of_others = self.guests.iter().filter(|(id, _)| **id != from);
        let taken: BTreeSet<Writer> = of_others.map(|(_, guest)| guest.writer).collect();
        let Some(guest) = self.guests.get_mut(&from) else {
            return Ok(Ok(Vec::new()));
        };
        let is_theirs = |writer: &Writer| match brings {
            Brings::OwnWriting => *writer == guest.writer,
            Brings::WhatIsMissing => !taken.contains(writer),
        };
        if !change.writers().iter().all(is_theirs) {
            return Ok(Err(Left::WriterTaken));
        }
        let length = self.text.length()?;
        // What it brings in may be taken out by it again, or take the place of something longer. Only when it
        // might be too long is it tried.
        if change.inserted() > 0 && length.saturating_add(change.inserted()) > MOST_TEXT {
            let longer = self.text.length_with(&change)?;
            if longer > MOST_TEXT && longer > length {
                return Ok(Err(Left::TooLong));
            }
        }
        let waiting: usize = self
            .unsaved
            .iter()
            .map(|unsaved| unsaved.change.len())
            .sum();
        if matches!(brings, Brings::OwnWriting) && waiting > MOST_UNSAVED {
            return Ok(Err(Left::Busy));
        }
        guest.sent += 1;
        let (person, count) = (guest.person, guest.sent);
        let new = self.text.put(&change)?;
        let waits = self.saving.iter().chain(&self.unsaved);
        if new.is_none() && !waits.into_iter().any(|unsaved| unsaved.guest == from) {
            return Ok(Ok(vec![Out::Kept(from, count)]));
        }
        // One that brought nothing waits for those before it: its place in the count tells of them, too.
        self.unsaved.push(Unsaved {
            guest: from,
            person,
            change: new.unwrap_or_default(),
            count,
        });
        Ok(Ok(Vec::new()))
    }

    /// What is to be stored now; `None` when nothing is, or something is being stored still.
    pub fn to_save(&mut self) -> Option<&[Unsaved]> {
        if !self.saving.is_empty() || self.unsaved.is_empty() {
            return None;
        }
        self.saving = std::mem::take(&mut self.unsaved);
        Some(&self.saving)
    }

    /// Goes on after what [`Self::to_save`] gave is stored.
    ///
    /// # Errors
    /// [`Damaged`] when the room has to be made anew.
    pub fn saved(&mut self) -> Result<Vec<Out>, Damaged> {
        let mut out = self.tell_saved(&BTreeSet::new());
        out.extend(self.let_in()?);
        Ok(out)
    }

    /// Goes on after what these sent was not stored, while the rest of it was: `text` is the text as it is stored
    /// now, and what waits still of the others is put into it.
    ///
    /// # Errors
    /// [`Damaged`] when the room has to be made anew.
    pub fn refused(
        &mut self,
        refused: &BTreeSet<GuestId>,
        text: JointText,
    ) -> Result<Vec<Out>, Damaged> {
        let mut out = self.tell_saved(refused);
        self.unsaved
            .retain(|unsaved| !refused.contains(&unsaved.guest));
        let waiting = self.unsaved.iter().map(|unsaved| unsaved.change.as_slice());
        text.put_all(waiting.filter(|change| !change.is_empty()))?;
        self.text = text;
        for guest in refused {
            out.extend(self.sent_away(*guest, Left::MayNotWrite));
        }
        out.extend(self.let_in()?);
        Ok(out)
    }

    fn tell_saved(&mut self, but: &BTreeSet<GuestId>) -> Vec<Out> {
        let mut out = Vec::new();
        let mut kept = BTreeMap::new();
        for saved in std::mem::take(&mut self.saving) {
            if but.contains(&saved.guest) {
                continue;
            }
            if self.guests.contains_key(&saved.guest) {
                kept.insert(saved.guest, saved.count);
            }
            if !saved.change.is_empty() {
                let message = Message::Change(saved.change);
                out.extend(self.to_all_but(Some(saved.guest), &message));
            }
        }
        out.extend(
            kept.into_iter()
                .map(|(guest, count)| Out::Kept(guest, count)),
        );
        out
    }

    /// Puts in what was stored by somebody else than the people here.
    ///
    /// # Errors
    /// [`Damaged`] when the room has to be made anew.
    pub fn catch_up<'b>(
        &mut self,
        stored: impl IntoIterator<Item = &'b [u8]>,
    ) -> Result<Vec<Out>, Damaged> {
        let Some(new) = self.text.put_all(stored)? else {
            return Ok(Vec::new());
        };
        Ok(self.to_all_but(None, &Message::Change(new)))
    }

    /// Somebody has closed the text. What they sent is stored all the same.
    pub fn leave(&mut self, guest: GuestId) -> Vec<Out> {
        self.arriving.retain(|arrival| arrival.guest != guest);
        let Some(gone) = self.guests.remove(&guest) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Some(last) = gone.presence.filter(|last| !last.is_gone()) {
            let message = Message::Presence(told([(gone.writer, &last.gone())].into_iter()));
            out = self.to_all_but(None, &message);
        }
        out.push(Out::People);
        out
    }

    fn sent_away(&mut self, guest: GuestId, why: Left) -> Vec<Out> {
        let mut out = vec![Out::Leaves(guest, why)];
        out.extend(self.leave(guest));
        out
    }

    /// Who has the text open, each with the number that they write under.
    pub fn people(&self) -> impl Iterator<Item = (GuestId, Writer)> {
        self.guests.iter().map(|(id, guest)| (*id, guest.writer))
    }

    /// Whether all that is in the text is stored.
    pub const fn has_stored_all(&self) -> bool {
        self.unsaved.is_empty() && self.saving.is_empty()
    }

    /// Whether nobody is here, nobody waits to come in and nothing waits to be stored.
    pub fn is_empty(&self) -> bool {
        self.guests.is_empty() && self.arriving.is_empty() && self.has_stored_all()
    }

    /// The text, with what is not stored yet.
    pub const fn text(&self) -> &JointText {
        &self.text
    }

    fn presences(&self) -> Option<Message> {
        let guests = self.guests.values();
        let present = guests.filter_map(|guest| Some((guest.writer, guest.presence.as_ref()?)));
        let present: Vec<_> = present.filter(|(_, last)| !last.is_gone()).collect();
        (!present.is_empty()).then(|| Message::Presence(told(present.into_iter())))
    }

    fn to_all_but(&self, but: Option<GuestId>, message: &Message) -> Vec<Out> {
        let others = self.guests.keys().filter(|id| Some(**id) != but);
        others.map(|id| Out::Send(*id, message.clone())).collect()
    }
}

/// What a change may have in it.
#[derive(Debug, Clone, Copy)]
enum Brings {
    /// What its sender wrote.
    OwnWriting,
    /// Also what others wrote who are not here to send it themselves.
    WhatIsMissing,
}

#[cfg(test)]
mod tests;
