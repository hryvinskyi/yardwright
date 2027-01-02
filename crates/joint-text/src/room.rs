//! The people who have one text open, and what each of them is told.
//!
//! What somebody sends is put into the text here at once, and goes to the others when it is stored: what they see
//! is never taken back. So nobody can have built upon what somebody else sent and is not stored yet, and a change
//! that does is refused.

mod waiting;

use std::collections::{BTreeMap, BTreeSet};

use crate::change::ChangeRefused;
use crate::message::Message;
use crate::presence::{Presence, told};
use crate::text::{Damaged, JointText, Known, Writer};

pub use waiting::Unsaved;
use waiting::{Brings, Sent, Waiting};

/// The longest text, in bytes, that somebody may make longer.
pub const MOST_TEXT: usize = 1024 * 1024;

/// How many bytes of changes may wait to be stored.
pub const MOST_UNSAVED: usize = 2 * 1024 * 1024;

/// How many bytes of a change are put into the text in no time.
const SHORT: usize = 64 * 1024;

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
    /// They write under the number of somebody else, or bring what that one wrote who gives it themself.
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
    /// So many changes of theirs are stored, counted from their answer to what the text is missing.
    Kept(GuestId, u64),
    /// They are in the room no more, and have to be told why.
    Leaves(GuestId, Left),
    /// Who is in the room is not as it was.
    People,
}

#[derive(Debug)]
struct Guest {
    person: PersonId,
    writer: Writer,
    presence: Option<Presence>,
    /// How many changes they sent. Before the first one, which brings what is missing here, nothing counts.
    sent: u64,
}

/// A text and the people who have it open.
pub struct Room {
    text: JointText,
    guests: BTreeMap<GuestId, Guest>,
    /// Whose each number is, since the room was made. Somebody can come back with more that they wrote under it.
    owners: BTreeMap<Writer, PersonId>,
    /// Those who wait until what the others sent is stored.
    arriving: Vec<Arrival>,
    /// The same of those who asked what they are missing.
    asking: BTreeMap<GuestId, Known>,
    waiting: Waiting,
}

impl Room {
    /// A room in which nobody is yet. All of the text is stored.
    ///
    /// # Errors
    /// [`Damaged`] when the library fails on it.
    pub fn new(text: JointText) -> Result<Self, Damaged> {
        Ok(Self {
            waiting: Waiting::beyond(text.known()?),
            text,
            guests: BTreeMap::new(),
            owners: BTreeMap::new(),
            arriving: Vec::new(),
            asking: BTreeMap::new(),
        })
    }

    /// Lets somebody in, as soon as everything that is in the text is stored.
    ///
    /// # Errors
    /// [`Damaged`] when the room has to be made anew.
    pub fn arrive(&mut self, arrival: Arrival) -> Result<Vec<Out>, Damaged> {
        self.arriving.push(arrival);
        self.go_on()
    }

    /// Serves those who wait until everything that is in the text is stored, and puts in what was held back for
    /// them.
    fn go_on(&mut self) -> Result<Vec<Out>, Damaged> {
        if self.waiting.is_any() {
            return Ok(Vec::new());
        }
        let mut out = self.let_in()?;
        for (guest, known) in std::mem::take(&mut self.asking) {
            let missing = self.text.since(&known)?;
            out.push(Out::Send(guest, Message::Missing(missing)));
        }
        let mut gone = BTreeSet::new();
        for sent in self.waiting.take_held() {
            let guest = sent.guest;
            if gone.contains(&guest) {
                continue;
            }
            match self.put(sent)? {
                Ok(told) => out.extend(told),
                Err(why) => {
                    gone.insert(guest);
                    out.extend(self.sent_away(guest, why));
                }
            }
        }
        Ok(out)
    }

    fn let_in(&mut self) -> Result<Vec<Out>, Damaged> {
        let mut out = Vec::new();
        for arrival in std::mem::take(&mut self.arriving) {
            let (id, writer) = (arrival.guest, arrival.writer);
            if *self.owners.entry(writer).or_insert(arrival.person) != arrival.person {
                out.push(Out::Leaves(id, Left::WriterTaken));
                continue;
            }
            let same = self.guests.iter().find(|(_, guest)| guest.writer == writer);
            if let Some(other) = same.map(|(other, _)| *other) {
                out.extend(self.sent_away(other, Left::Replaced));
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
                    self.asking.insert(from, known);
                    return self.go_on();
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
            Message::Missing(change) => self.sent(from, change, Brings::WhatIsMissing)?,
            Message::Change(change) => self.sent(from, change, Brings::OwnWriting)?,
        };
        Ok(match taken {
            Ok(out) => out,
            Err(left) => self.sent_away(from, left),
        })
    }

    /// Takes a change, which waits while somebody is to get the text as it is stored.
    fn sent(
        &mut self,
        from: GuestId,
        change: Vec<u8>,
        brings: Brings,
    ) -> Result<Result<Vec<Out>, Left>, Damaged> {
        let Some(guest) = self.guests.get_mut(&from) else {
            return Ok(Ok(Vec::new()));
        };
        let is_first = guest.sent == 0;
        if is_first && matches!(brings, Brings::OwnWriting) {
            // What they bring first has it, too.
            return Ok(Ok(Vec::new()));
        }
        // What they bring first can be as long as everything that they wrote without a connection.
        if !is_first && self.waiting.bytes() > MOST_UNSAVED {
            return Ok(Err(Left::Busy));
        }
        guest.sent += 1;
        let sent = Sent {
            guest: from,
            person: guest.person,
            writer: guest.writer,
            brings,
            change,
            count: guest.sent,
        };
        let are_awaiting = !self.arriving.is_empty() || !self.asking.is_empty();
        // Nothing overtakes what is held back, also when whoever it was for has left.
        let is_held = are_awaiting || self.waiting.held().next().is_some();
        if is_held && self.waiting.is_any() {
            self.waiting.hold(sent);
            return Ok(Ok(Vec::new()));
        }
        self.put(sent)
    }

    fn put(&mut self, sent: Sent) -> Result<Result<Vec<Out>, Left>, Damaged> {
        let (from, count) = (sent.guest, sent.count);
        let known = self.text.known()?;
        let change = match self.waiting.read(sent.change, from, &known) {
            Ok(change) => change,
            Err(refused) => return Ok(Err(Left::Refused(refused))),
        };
        let is_theirs = |writer: &Writer| match sent.brings {
            Brings::OwnWriting => *writer == sent.writer,
            Brings::WhatIsMissing => {
                let owner = self.owners.get(writer);
                let mut others = self.guests.iter().filter(|(id, _)| **id != from);
                owner.is_none_or(|owner| *owner == sent.person)
                    && others.all(|(_, guest)| guest.writer != *writer)
            }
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
        let new = self.text.put(&change)?;
        let is_stored = self
            .waiting
            .add((from, sent.person, count), change, new, &known)?;
        Ok(Ok(if is_stored {
            vec![Out::Kept(from, count)]
        } else {
            Vec::new()
        }))
    }

    /// Whether it can take long to [`Self::take`] this.
    pub fn is_costly(&self, message: &Message) -> bool {
        match message {
            Message::Missing(change) | Message::Change(change) => self.is_long(change.len()),
            Message::AskMissing(_) | Message::Presence(_) | Message::AskPresence => false,
        }
    }

    /// Whether it can take long to go on once what is stored now is stored.
    pub fn holds_costly(&self) -> bool {
        self.waiting.held().any(|length| self.is_long(length))
    }

    fn is_long(&self, change: usize) -> bool {
        let length = self.text.length().unwrap_or(MOST_TEXT);
        change > SHORT || length.saturating_add(change) > MOST_TEXT
    }

    /// What is to be stored now; `None` when nothing is, or something is being stored still.
    pub fn to_save(&mut self) -> Option<&[Unsaved]> {
        self.waiting.take_next()
    }

    /// Goes on after what [`Self::to_save`] gave is stored.
    ///
    /// # Errors
    /// [`Damaged`] when the room has to be made anew.
    pub fn saved(&mut self) -> Result<Vec<Out>, Damaged> {
        let mut out = self.tell_saved(&BTreeSet::new());
        out.extend(self.go_on()?);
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
        self.waiting.forget(refused, text.known()?);
        text.put_all(self.waiting.unsaved())?;
        self.text = text;
        for guest in refused {
            out.extend(self.sent_away(*guest, Left::MayNotWrite));
        }
        out.extend(self.go_on()?);
        Ok(out)
    }

    fn tell_saved(&mut self, but: &BTreeSet<GuestId>) -> Vec<Out> {
        let mut out = Vec::new();
        let mut kept = BTreeMap::new();
        for saved in self.waiting.saved(but) {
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
        let before = self.text.known()?;
        let Some(new) = self.text.put_all(stored)? else {
            return Ok(Vec::new());
        };
        self.waiting.stored(&self.text.known()?.beyond(&before));
        Ok(self.to_all_but(None, &Message::Change(new)))
    }

    /// Somebody has closed the text. What they sent is stored all the same.
    pub fn leave(&mut self, guest: GuestId) -> Vec<Out> {
        self.arriving.retain(|arrival| arrival.guest != guest);
        self.asking.remove(&guest);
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

    /// Whether all that was sent is stored.
    pub fn has_stored_all(&self) -> bool {
        !self.waiting.is_any() && self.waiting.held().next().is_none()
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

#[cfg(test)]
mod tests;
