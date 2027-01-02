//! The text itself, and what Yjs knows of it.

use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};

use yrs::block::ClientID;
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Doc, GetString, ReadTxn, StateVector, Text, TextRef, Transact, Update};

use crate::change::TextChange;
use crate::difference::between;
use crate::wire::{MOST, Malformed, Reader};

/// The name that the text has in a document of Yjs, which can hold many things.
pub(crate) const NAME: &str = "text";

/// The library could not go on with the text: what is held of it in memory is not to be used any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("what is kept of the joint text is damaged")]
pub struct Damaged;

/// Who writes into the text. A number that two have at the same time, or that comes back after something it
/// wrote was lost, spoils the text, so everybody takes a new one each time they begin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Writer(u64);

impl Writer {
    /// The writer of a number that came from chance. What a program in JavaScript could not count is left out.
    pub const fn of(random: u64) -> Self {
        Self(random & MOST)
    }

    /// The number.
    pub const fn number(self) -> u64 {
        self.0
    }
}

/// How far what each writer wrote is known.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Known(StateVector);

impl Known {
    /// Reads what somebody says they have.
    ///
    /// # Errors
    /// [`Damaged`] when the bytes say no such thing.
    pub fn read(bytes: &[u8]) -> Result<Self, Damaged> {
        pairs(bytes).map_err(|Malformed| Damaged)?;
        let read = guarded(|| StateVector::decode_v1(bytes).map_err(|_| Damaged))?;
        Ok(Self(read))
    }

    /// The bytes that [`Self::read`] reads.
    pub fn bytes(&self) -> Vec<u8> {
        self.0.encode_v1()
    }

    /// Whether all that `other` knows is known here.
    pub fn covers(&self, other: &Self) -> bool {
        let mut writers = other.0.iter();
        writers.all(|(writer, clock)| self.0.get(writer) >= *clock)
    }

    /// Whether anything that this writer wrote is known.
    pub fn has(&self, writer: Writer) -> bool {
        self.of(writer.0) > 0
    }

    pub(crate) fn of(&self, writer: u64) -> u32 {
        self.0.get(&ClientID::new(writer))
    }

    /// What is known once all that `other` knows is known, too.
    pub(crate) fn take_in(&mut self, other: &Self) {
        for (writer, clock) in other.0.iter() {
            self.0.set_max(*writer, *clock);
        }
    }

    /// As far as these writers have come.
    pub(crate) fn reaching(writers: impl IntoIterator<Item = (u64, u32)>) -> Self {
        let mut known = Self::default();
        for (writer, clock) in writers {
            known.0.set_max(ClientID::new(writer), clock);
        }
        known
    }

    /// That of it which `before` did not know.
    pub(crate) fn beyond(&self, before: &Self) -> Self {
        let all = self.0.iter().map(|(writer, clock)| (writer.get(), *clock));
        Self::reaching(all.filter(|(writer, clock)| *clock > before.of(*writer)))
    }
}

/// A piece of the text, in bytes, and what comes in its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Put {
    /// Where the piece is.
    pub at: Range<usize>,
    /// What is there then.
    pub text: String,
}

/// A text that several people change.
pub struct JointText {
    doc: Doc,
    text: TextRef,
}

impl JointText {
    /// A text that nobody has changed jointly yet. Two that are begun with the same words have nothing in
    /// common: whoever has another one may not put changes of it into this.
    ///
    /// # Errors
    /// [`Damaged`] when the library fails.
    pub fn begun(text: &str, writer: Writer) -> Result<Self, Damaged> {
        let joint = Self::empty(writer)?;
        guarded(|| {
            joint.text.insert(&mut joint.doc.transact_mut(), 0, text);
            Ok(())
        })?;
        Ok(joint)
    }

    /// The text of a state that [`Self::state`] gave, with the changes that came after it. What is changed here
    /// is written by `writer`.
    ///
    /// # Errors
    /// [`Damaged`] when the bytes are no such state or changes.
    pub fn kept<'b>(
        state: &'b [u8],
        changes: impl IntoIterator<Item = &'b [u8]>,
        writer: Writer,
    ) -> Result<Self, Damaged> {
        let joint = Self::empty(writer)?;
        joint.put_all(std::iter::once(state).chain(changes))?;
        Ok(joint)
    }

    fn empty(writer: Writer) -> Result<Self, Damaged> {
        guarded(|| {
            let doc = Doc::with_client_id(writer.0);
            let text = doc.get_or_insert_text(NAME);
            Ok(Self { doc, text })
        })
    }

    /// Puts in what this library wrote before, and answers what of it was new; `None` when nothing was.
    ///
    /// # Errors
    /// [`Damaged`] when it is no such change, or one that it stands on is missing.
    pub fn put_all<'b>(
        &self,
        changes: impl IntoIterator<Item = &'b [u8]>,
    ) -> Result<Option<Vec<u8>>, Damaged> {
        guarded(|| {
            let mut txn = self.doc.transact_mut();
            for change in changes {
                let change = Update::decode_v1(change).map_err(|_| Damaged)?;
                txn.apply_update(change).map_err(|_| Damaged)?;
            }
            if txn.has_missing_updates() {
                return Err(Damaged);
            }
            let is_same = txn.before_state() == &txn.state_vector() && txn.delete_set().is_empty();
            Ok((!is_same).then(|| txn.encode_update_v1()))
        })
    }

    /// Puts in what somebody sent, and answers what of it was new; `None` when nothing was.
    ///
    /// # Errors
    /// [`Damaged`] when the library fails on it.
    pub fn put(&self, change: &TextChange) -> Result<Option<Vec<u8>>, Damaged> {
        self.put_all([change.bytes()])
    }

    /// Replaces pieces of the text, which are in the order of their places and do not overlap, and answers that
    /// change; `None` when there are none.
    ///
    /// # Errors
    /// [`Damaged`] when a piece is not in the text.
    pub fn replace(&self, pieces: &[Put]) -> Result<Option<Vec<u8>>, Damaged> {
        if pieces.is_empty() {
            return Ok(None);
        }
        guarded(|| {
            let mut txn = self.doc.transact_mut();
            for piece in pieces.iter().rev() {
                let place = |at: usize| u32::try_from(at).map_err(|_| Damaged);
                let (begins, length) = (place(piece.at.start)?, place(piece.at.len())?);
                self.text.remove_range(&mut txn, begins, length);
                self.text.insert(&mut txn, begins, &piece.text);
            }
            Ok(Some(txn.encode_update_v1()))
        })
    }

    /// Makes `text` of the text by replacing no more than differs, and answers that change; `None` when it is so
    /// already.
    ///
    /// # Errors
    /// [`Damaged`] when the library fails.
    pub fn turn_into(&self, text: &str) -> Result<Option<Vec<u8>>, Damaged> {
        self.replace(&between(&self.text()?, text))
    }

    /// The words.
    ///
    /// # Errors
    /// [`Damaged`] when the library fails.
    pub fn text(&self) -> Result<String, Damaged> {
        guarded(|| Ok(self.text.get_string(&self.doc.transact())))
    }

    /// How many bytes the words take.
    ///
    /// # Errors
    /// [`Damaged`] when the library fails.
    pub fn length(&self) -> Result<usize, Damaged> {
        let length = guarded(|| Ok(self.text.len(&self.doc.transact())))?;
        usize::try_from(length).map_err(|_| Damaged)
    }

    /// How many bytes the words would take with a change that is not put in.
    ///
    /// # Errors
    /// [`Damaged`] when the library fails on it.
    pub fn length_with(&self, change: &TextChange) -> Result<usize, Damaged> {
        let state = self.state()?;
        let writer = Writer(self.doc.client_id().get());
        Self::kept(&state, [change.bytes()], writer)?.length()
    }

    /// Everything that is known of the text, to go on from with [`Self::kept`].
    ///
    /// # Errors
    /// [`Damaged`] when the library fails.
    pub fn state(&self) -> Result<Vec<u8>, Damaged> {
        self.since(&Known::default())
    }

    /// What somebody is missing who has this much.
    ///
    /// # Errors
    /// [`Damaged`] when the library fails.
    pub fn since(&self, known: &Known) -> Result<Vec<u8>, Damaged> {
        guarded(|| Ok(self.doc.transact().encode_diff_v1(&known.0)))
    }

    /// How far everybody's writing is in it.
    ///
    /// # Errors
    /// [`Damaged`] when the library fails.
    pub fn known(&self) -> Result<Known, Damaged> {
        guarded(|| Ok(Known(self.doc.transact().state_vector())))
    }
}

/// Goes through the writers and places that somebody sent: the library makes room for as many as they say.
fn pairs(bytes: &[u8]) -> Result<(), Malformed> {
    let mut reader = Reader::new(bytes);
    for _ in 0..reader.count(2)? {
        reader.number()?;
        reader.short()?;
    }
    if reader.left() > 0 {
        return Err(Malformed);
    }
    Ok(())
}

/// Runs the library, which panics on what it does not expect.
fn guarded<T>(work: impl FnOnce() -> Result<T, Damaged>) -> Result<T, Damaged> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or(Err(Damaged))
}

#[cfg(test)]
mod tests;
