//! Telling a member outside yw that something waits for them: a raised message that went
//! unseen, or an escalation they are to settle, told through a channel of their own — Slack,
//! Telegram or email — that they confirmed with a one-time code.
//!
//! Whether a member is told is decided here from the facts the caller read; when a notice is sent,
//! how a failed send is retried and how many notices a channel takes in an hour too; and what a
//! notice says. Nothing here draws a code or reads a clock: the values and the time come in.

mod channel;
mod code;
mod due;
mod notice;
mod schedule;

#[cfg(test)]
mod tests;

pub use channel::{AddressError, ChannelAddress, ChannelKind, ChannelKindError, MailAddress};
pub use code::{
    CODE_ALPHABET, CODE_LEN, CONFIRM_FOR, CONFIRM_TRIES, ConfirmCode, ConfirmCodeError,
    ConfirmRefused, PendingConfirm, decide_confirm, message_can_carry_a_code,
};
pub use due::{
    EscalationFacts, MessageFacts, NOTIFY_AFTER, NOTIFY_LOOKBACK, NotifySubject,
    NotifySubjectError, escalation_notification_due, escalation_notification_withdrawn,
    message_notification_due, message_notification_withdrawn, waited_too_long,
};
pub use notice::{
    LINE_OVERHEAD, LINES_PER_NOTICE, NoticeKind, NoticeLine, NoticeText, NoticeTextLine,
    confirm_text, inbox_path, link_refused_text, linked_text, notice,
};
pub use schedule::{
    Batch, PER_HOUR, RETRY_AFTER, SEND_LEASE, SendFailureKind, SendNext, after_failure,
    decide_batch,
};
