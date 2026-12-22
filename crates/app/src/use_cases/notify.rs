//! Telling members outside their sessions: their own channels and the codes that confirm them,
//! the sweep that decides who is told about what, the sender that tells them, and the pass that
//! links a chat to a member by the code they send the server's bot.
//!
//! The sweep records each notification and its sends in the store, and the sender sends what is
//! recorded, so a decision to tell someone outlives any failure of the channel; a send is retried
//! by the sender's next pass, never inside an adapter.

mod channels;
mod facts;
mod links;
mod send;
pub(super) use send::break_channel;
mod tick;

#[cfg(test)]
mod tests;

pub use channels::{
    CODE_RESEND_AFTER, ChannelSet, ChannelStanding, ChannelView, ConfirmedChannel, ManageChannels,
};
pub use links::{LinkReport, TakeChannelLinks};
pub use send::{GROUPS_PER_PASS, SendNotifications, SendReport};
pub use tick::{NotifySweep, TickNotifications};
