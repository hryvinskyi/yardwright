//! Sending a member the link that signs a browser in as them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use time::OffsetDateTime;

use yw_domain::notify::{MailAddress, SendFailureKind};
use yw_domain::sign_in::{LETTER_AGAIN_AFTER, MailPace};

use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, FailureReason, Letter, Mailer, Pacer, Store};
use crate::public_url::PublicUrl;
use crate::records::ChannelState;
use crate::use_cases::SignInTickets;
use crate::use_cases::sign_in_tickets::{IssuedTicket, signed_in_by};
use crate::utc_text::utc_minute;

/// What a server sends the links with.
struct Post {
    mailer: Arc<dyn Mailer>,
    base: PublicUrl,
}

/// Sends links to sign in. One goes only to an address that a member confirmed and lets sign them in, as it
/// is written there. Whoever asks is told nothing of whether one went: anybody may ask, for any address.
pub struct SignInByMail {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    pacer: Arc<dyn Pacer>,
    tickets: Arc<SignInTickets>,
    /// `None` where nobody signs in by mail.
    post: Option<Post>,
    /// The letters that went lately, by the address they went to.
    paces: Mutex<HashMap<MailAddress, MailPace>>,
}

impl SignInByMail {
    /// Builds the use case over the tickets that its links hold.
    pub fn new(deps: &Dependencies, tickets: Arc<SignInTickets>) -> Self {
        let post = deps.mailer.clone().zip(deps.public_url.clone());
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            pacer: deps.pacer.clone(),
            tickets,
            post: post
                .filter(|_| deps.mail_sign_in)
                .map(|(mailer, base)| Post { mailer, base }),
            paces: Mutex::default(),
        }
    }

    /// Whether members can sign in by mail here: the server sends mail and its operator allows it.
    pub fn is_offered(&self) -> bool {
        self.post.is_some()
    }

    /// Sends the link to whoever signs in by this address, whatever the case of its letters. `page` is the
    /// address on this server of the page that signs in with a ticket, to which the ticket is added behind a
    /// `#`. It answers nothing of whom it found, and is waited for by nobody who asks from outside: the time
    /// it takes tells them apart.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub async fn ask(&self, address: &MailAddress, page: &str) -> Result<(), AppError> {
        let Some(post) = &self.post else {
            return Ok(());
        };
        let now = self.clock.now();
        let mut letters = Vec::new();
        for mailbox in self.signing_in(address, now).await? {
            if self.may_go(&mailbox, now) {
                let ticket = self.tickets.issue_to(mailbox.clone());
                letters.push((letter(&post.base, page, mailbox, &ticket), ticket));
            }
        }
        self.send(&*post.mailer, letters).await;
        Ok(())
    }

    /// Sends the letters, and again a little later those that the mail server could not take just then. The
    /// link of a letter that does not go in the end works no more. A letter that may arrive all the same is
    /// neither sent again nor loses its link.
    async fn send(&self, mailer: &dyn Mailer, mut letters: Vec<(Letter, IssuedTicket)>) {
        for again_after in LETTER_AGAIN_AFTER.map(Some).into_iter().chain([None]) {
            let mut unsent = Vec::new();
            for (letter, ticket) in letters {
                let Err(failure) = mailer.send(&letter).await else {
                    continue;
                };
                if failure.reason == FailureReason::Unanswered {
                    tracing::warn!(reason = %failure.reason, "a link to sign in may not have been sent");
                    continue;
                }
                if failure.kind == SendFailureKind::Transient && again_after.is_some() {
                    unsent.push((letter, ticket));
                    continue;
                }
                tracing::warn!(reason = %failure.reason, "a link to sign in was not sent");
                self.tickets.withdraw(&ticket);
            }
            letters = unsent;
            let Some(wait) = again_after.filter(|_| !letters.is_empty()) else {
                return;
            };
            self.pacer.wait(wait).await;
        }
    }

    /// Forgets the letters of long ago. Of how many addresses that was.
    pub fn forget(&self) -> usize {
        let now = self.clock.now();
        let mut paces = self.lock();
        let before = paces.len();
        paces.retain(|_, pace| !pace.is_over(now));
        before - paces.len()
    }

    /// The addresses that sign somebody in and are this one but for the case of their letters, each as its
    /// members wrote it.
    async fn signing_in(
        &self,
        address: &MailAddress,
        now: OffsetDateTime,
    ) -> Result<Vec<MailAddress>, AppError> {
        let mut tx = self.store.read().await?;
        let mut written: Vec<MailAddress> = Vec::new();
        for found in tx.channels_signing_in(address).await? {
            if let ChannelState::Confirmed { address, .. } = &found.record.state {
                let mailbox = MailAddress::parse(address.as_str())?;
                if !written.contains(&mailbox) {
                    written.push(mailbox);
                }
            }
        }
        let mut signing_in = Vec::new();
        for mailbox in written {
            if !signed_in_by(&mut *tx, &mailbox, now).await?.is_empty() {
                signing_in.push(mailbox);
            }
        }
        Ok(signing_in)
    }

    /// Whether a letter may go to this address now, which counts it, one that the mail server then refuses too.
    fn may_go(&self, mailbox: &MailAddress, now: OffsetDateTime) -> bool {
        let has_link = self.tickets.has_link_to(mailbox);
        let mut paces = self.lock();
        let pace = paces.entry(mailbox.clone()).or_default();
        let allowed = pace.allows(now, has_link);
        if allowed {
            pace.count(now);
        }
        allowed
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<MailAddress, MailPace>> {
        self.paces.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The letter with the link. It names neither a member nor a project: somebody else may read it.
fn letter(base: &PublicUrl, page: &str, to: MailAddress, ticket: &IssuedTicket) -> Letter {
    // The secret stands behind the #, which a browser sends to no server.
    let link = base.join(&format!("{page}#{}", ticket.ticket.expose()));
    let until = utc_minute(ticket.expires_at);
    let server = base.as_str();
    Letter {
        to,
        subject: "Your link to sign in to yw".to_owned(),
        body: format!(
            "Somebody asked to sign in with this address to yw at {server}.\n\n\
             If it was you, open this link in the browser you want to sign in:\n{link}\n\n\
             It works once, until {until}. Whoever opens it can sign in as you, so pass it on to nobody.\n\
             If it was not you, ignore this mail: without the link nobody gets in.\n"
        ),
    }
}

#[cfg(test)]
#[path = "sign_in_by_mail_tests.rs"]
mod tests;
