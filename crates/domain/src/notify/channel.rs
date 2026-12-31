//! Where a member is told: the kinds of outside channel, and an address on each.

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::text::string_value;

/// An outside channel a member can be told through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    /// A direct message from the server's Slack bot.
    Slack,
    /// A message from the server's Telegram bot, in the chat the member linked.
    Telegram,
    /// A mail from the server's mail account.
    Email,
}

/// Why a text is not a channel kind.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ChannelKindError {
    /// The text is none of the keys.
    #[error("a channel is slack, telegram or email")]
    Unknown,
}

impl ChannelKind {
    /// Every kind.
    pub const ALL: [Self; 3] = [Self::Slack, Self::Telegram, Self::Email];

    /// The stable key: `slack`, `telegram` or `email`.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Slack => "slack",
            Self::Telegram => "telegram",
            Self::Email => "email",
        }
    }

    /// The kind of this key.
    ///
    /// # Errors
    /// [`ChannelKindError::Unknown`] for any other text.
    pub fn parse(text: &str) -> Result<Self, ChannelKindError> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.key() == text)
            .ok_or(ChannelKindError::Unknown)
    }

    /// The rule an address on this kind of channel keeps.
    const fn address_rule(self) -> fn(&str) -> Result<(), AddressError> {
        match self {
            Self::Slack => slack_member,
            Self::Telegram => telegram_chat,
            Self::Email => email,
        }
    }
}

impl fmt::Display for ChannelKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

/// An address on one kind of channel, valid for that kind by construction: a Slack member id, a
/// Telegram chat id, or an email address.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChannelAddress {
    kind: ChannelKind,
    text: String,
}

/// Why a text is not an address on a channel, one rule per variant.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AddressError {
    /// Not a Slack member id.
    #[error(
        "a Slack member id is U or W followed by 2 to 20 capital letters or digits, as your Slack profile shows it"
    )]
    SlackMember,
    /// Not a Telegram chat id.
    #[error("a Telegram chat id is a whole number, as Telegram writes it")]
    TelegramChat,
    /// Longer than an email address may be.
    #[error("an email address is at most 254 characters")]
    EmailTooLong,
    /// No `@`, or more than one.
    #[error("an email address has exactly one @")]
    EmailAt,
    /// The part before the `@` is empty or too long.
    #[error("the part of an email address before the @ is 1 to 64 characters")]
    EmailLocalPart,
    /// The part after the `@` is not a domain.
    #[error(
        "the part of an email address after the @ is a domain with a dot and no empty part, like example.com"
    )]
    EmailDomain,
    /// A character no email address yw sends to may hold.
    #[error("an email address has no spaces, control characters or any of < > ( ) , ; : \" [ ] \\")]
    EmailCharacter,
}

impl ChannelAddress {
    /// The address `text` names on a channel of `kind`, taken as written.
    ///
    /// # Errors
    /// The [`AddressError`] of the first rule of that kind the text breaks.
    pub fn parse(kind: ChannelKind, text: &str) -> Result<Self, AddressError> {
        kind.address_rule()(text)?;
        Ok(Self {
            kind,
            text: text.to_owned(),
        })
    }

    /// The kind of channel it is an address on.
    pub const fn kind(&self) -> ChannelKind {
        self.kind
    }

    /// The address as the channel reads it.
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

/// An email address, by the rule of [`ChannelKind::Email`], for a mail to somebody who has no channel
/// yet.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct MailAddress(String);

impl MailAddress {
    /// The address `text` names, taken as written.
    ///
    /// # Errors
    /// The [`AddressError`] of the first rule the text breaks.
    pub fn parse(text: &str) -> Result<Self, AddressError> {
        email(text)?;
        Ok(Self(text.to_owned()))
    }

    /// Whether both name one mailbox: they differ at most in the case of Latin letters, which no mail
    /// server in use tells apart.
    pub fn is_same_mailbox(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&other.0)
    }
}

string_value!(MailAddress, AddressError);

/// The most characters a Slack member id holds after its prefix.
const SLACK_ID_MAX: usize = 20;
/// The fewest characters a Slack member id holds after its prefix.
const SLACK_ID_MIN: usize = 2;
/// The most characters an email address holds.
const EMAIL_MAX: usize = 254;
/// The most characters the part of an email address before the `@` holds.
const EMAIL_LOCAL_MAX: usize = 64;
/// The characters an email address yw sends to never holds, besides whitespace and control
/// characters.
const EMAIL_FORBIDDEN: [char; 11] = ['<', '>', '(', ')', ',', ';', ':', '"', '[', ']', '\\'];

/// A Slack member id: `U` or `W`, then 2 to 20 capital ASCII letters or digits.
fn slack_member(text: &str) -> Result<(), AddressError> {
    let id = text
        .strip_prefix('U')
        .or_else(|| text.strip_prefix('W'))
        .ok_or(AddressError::SlackMember)?;
    let fits = (SLACK_ID_MIN..=SLACK_ID_MAX).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    fits.then_some(()).ok_or(AddressError::SlackMember)
}

/// A Telegram chat id: a 64-bit signed number in the decimal form Telegram writes, with no sign
/// for a positive one and no leading zero.
fn telegram_chat(text: &str) -> Result<(), AddressError> {
    let canonical = text.parse::<i64>().is_ok_and(|id| id.to_string() == text);
    canonical.then_some(()).ok_or(AddressError::TelegramChat)
}

/// An email address: at most 254 characters with no whitespace, control character or any of
/// [`EMAIL_FORBIDDEN`]; exactly one `@`; 1 to 64 characters before it; after it, a domain with a
/// dot and no empty label.
fn email(text: &str) -> Result<(), AddressError> {
    if text
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || EMAIL_FORBIDDEN.contains(&c))
    {
        return Err(AddressError::EmailCharacter);
    }
    if text.chars().count() > EMAIL_MAX {
        return Err(AddressError::EmailTooLong);
    }
    let (local, domain) = text.split_once('@').ok_or(AddressError::EmailAt)?;
    if domain.contains('@') {
        return Err(AddressError::EmailAt);
    }
    if local.is_empty() || local.chars().count() > EMAIL_LOCAL_MAX {
        return Err(AddressError::EmailLocalPart);
    }
    if !domain.contains('.') || domain.split('.').any(str::is_empty) {
        return Err(AddressError::EmailDomain);
    }
    Ok(())
}
