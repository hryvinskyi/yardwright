//! What goes between somebody who has the text open and the one who keeps it, in the messages that the
//! libraries of Yjs send (`y-protocols`).

use crate::wire::{Malformed, Reader, Writing};

const SYNC: u64 = 0;
const PRESENCE: u64 = 1;
const ASK_PRESENCE: u64 = 3;

const ASK_MISSING: u64 = 0;
const MISSING: u64 = 1;
const CHANGE: u64 = 2;

/// One message about a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// How far the sender knows the text, who asks for the rest.
    AskMissing(Vec<u8>),
    /// What the other was missing.
    Missing(Vec<u8>),
    /// A change that was just made.
    Change(Vec<u8>),
    /// Where people are in the text.
    Presence(Vec<u8>),
    /// Asks where they are.
    AskPresence,
}

impl Message {
    /// Reads a message, and the number of the text that it is about among those open on the connection.
    ///
    /// # Errors
    /// [`Malformed`] when it is none.
    pub fn read(bytes: &[u8]) -> Result<(u32, Self), Malformed> {
        let mut reader = Reader::new(bytes);
        let text = reader.short()?;
        let message = match reader.number()? {
            SYNC => {
                let kind = reader.number()?;
                let piece = reader.piece()?.to_vec();
                match kind {
                    ASK_MISSING => Self::AskMissing(piece),
                    MISSING => Self::Missing(piece),
                    CHANGE => Self::Change(piece),
                    _ => return Err(Malformed),
                }
            }
            PRESENCE => Self::Presence(reader.piece()?.to_vec()),
            ASK_PRESENCE => Self::AskPresence,
            _ => return Err(Malformed),
        };
        if reader.left() > 0 {
            return Err(Malformed);
        }
        Ok((text, message))
    }

    /// The bytes that [`Self::read`] reads.
    pub fn bytes(&self, text: u32) -> Vec<u8> {
        let to = Writing::default().number(u64::from(text));
        let written = match self {
            Self::AskMissing(known) => to.number(SYNC).number(ASK_MISSING).piece(known),
            Self::Missing(change) => to.number(SYNC).number(MISSING).piece(change),
            Self::Change(change) => to.number(SYNC).number(CHANGE).piece(change),
            Self::Presence(people) => to.number(PRESENCE).piece(people),
            Self::AskPresence => to.number(ASK_PRESENCE),
        };
        written.bytes()
    }
}

#[cfg(test)]
mod tests;
