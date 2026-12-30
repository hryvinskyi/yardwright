//! Mails to people who are no members yet.

use std::fmt;

use async_trait::async_trait;

use yw_domain::notify::MailAddress;

use super::notify::SendFailure;

/// A plain-text mail yw wrote. It may carry a secret for whoever reads it, so `Debug` shows nothing
/// of it.
#[derive(Clone, PartialEq, Eq)]
pub struct Letter {
    /// Whom it goes to. Nobody confirmed that the address is theirs.
    pub to: MailAddress,
    /// Its subject, one line.
    pub subject: String,
    /// Its text.
    pub body: String,
}

impl fmt::Debug for Letter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Letter(***)")
    }
}

/// Sends mails.
#[async_trait]
pub trait Mailer: Send + Sync {
    /// Sends the letter, once, within the adapter's own time limit, which stays below the limit a
    /// request to the server has.
    ///
    /// # Errors
    /// The [`SendFailure`] of a letter the mail server did not take.
    async fn send(&self, letter: &Letter) -> Result<(), SendFailure>;
}
