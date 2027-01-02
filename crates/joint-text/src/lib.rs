//! A text that several people change at the same time, kept in step between them by the rules of Yjs.
//!
//! [`JointText`] holds the text and what Yjs knows of it. What a stranger sends is read by [`TextChange`] first,
//! which takes a change of one plain text and nothing else, so the library beneath never sees bytes that it was
//! not made for.
//!
//! [`Room`] keeps the people who have the text open in step: what one of them sends reaches the others once it is
//! stored, and a cursor at once. It answers what is to be sent and stored, and does neither itself.
//!
//! Nothing here knows whose text it is, where it is kept or how the bytes travel.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

mod change;
mod difference;
mod message;
mod presence;
mod room;
mod text;
mod wire;

pub use change::{ChangeRefused, TextChange};
pub use message::Message;
pub use presence::MOST_PRESENCE;
pub use room::{Arrival, GuestId, Left, MOST_TEXT, MOST_UNSAVED, Out, PersonId, Room, Unsaved};
pub use text::{Damaged, JointText, Known, Put, Writer};
pub use wire::Malformed;
