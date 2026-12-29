//! The outside channels yw tells members through: a Slack bot's direct messages, a Telegram bot's
//! messages and the inbox it reads its links from, and mail through an SMTP server.
//!
//! Each adapter sends once, within a time limit below the one a request to the server has, and
//! answers a failure as a category it chose itself; it never retries, since the caller's schedule
//! is the one place that does. Nothing an adapter returns, prints or logs carries a token, a
//! password, an address or the channel's own words. Each is built from configuration values the
//! caller read; nothing here reads the environment.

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

mod email;
mod error;
mod http;
mod secret;
mod slack;
mod telegram;

pub use email::{EmailSender, SmtpLogin, SmtpSecurity, SmtpSettings};
pub use error::NotifyError;
pub use secret::Secret;
pub use slack::{SLACK_API, SlackSender};
pub use telegram::{TELEGRAM_API, TelegramBot, TelegramInbox, TelegramSender};

use yw_app::ports::SendFailure;
use yw_domain::notify::SendFailureKind;

use yw_app::ports::FailureReason;

/// A failure the channel may get over: the send is tried again later.
const fn transient(reason: FailureReason) -> SendFailure {
    SendFailure {
        kind: SendFailureKind::Transient,
        reason,
    }
}

/// A failure the channel would answer again: the send is given up.
const fn permanent(reason: FailureReason) -> SendFailure {
    SendFailure {
        kind: SendFailureKind::Permanent,
        reason,
    }
}

/// The channel's answer that the address itself does not exist or refuses the bot.
const fn address_gone() -> SendFailure {
    SendFailure {
        kind: SendFailureKind::AddressGone,
        reason: FailureReason::UnknownAddress,
    }
}

/// Makes `ring` the process's TLS provider when none is installed yet, so a server that builds no
/// other client still has one.
fn install_crypto_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}
