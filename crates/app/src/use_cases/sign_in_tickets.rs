//! Signing a browser in with a ticket in place of a token, for a member whose token is at work elsewhere
//! already, such as in their terminal.
//!
//! The tickets are kept in memory alone: one works for a minute, so a restart of the server ends none
//! that is worth a row in the database, and no copy of the database holds any.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use time::{Duration, OffsetDateTime};

use yw_domain::ids::{MemberId, ProjectId};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, SignInRefused};
use crate::ports::{Clock, Store, TokenGenerator, TokenHasher, Tx};
use crate::records::InProject;
use crate::token::{SecretToken, TokenHash};
use crate::use_cases::authenticate::authenticate_hash_in;
use crate::use_cases::{OpenUiSession, OpenedUiSession};

/// How long a ticket signs a browser in.
pub const TICKET_LIFETIME: Duration = Duration::minutes(1);

/// A ticket just issued.
#[derive(Debug)]
pub struct IssuedTicket {
    /// The ticket. It is shown once; only its hash is kept.
    pub ticket: SecretToken,
    /// Since when it signs nobody in.
    pub expires_at: OffsetDateTime,
}

/// What is kept of a ticket.
struct Kept {
    ticket: TokenHash,
    /// The token it was asked for with, whose session it opens.
    token: TokenHash,
    expires_at: OffsetDateTime,
}

/// Issues tickets and signs browsers in with them. A ticket works once and for a minute, and a newer one
/// of the same member ends it. It is as good as the token it was asked for with: once that token is
/// revoked, or its member or project is gone, it signs nobody in. Every ticket that signs nobody in is
/// refused alike, whatever became of it.
pub struct SignInTickets {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    tokens: Arc<dyn TokenGenerator>,
    hasher: Arc<dyn TokenHasher>,
    opening: OpenUiSession,
    /// The ticket of each member who has one.
    kept: Mutex<HashMap<(ProjectId, MemberId), Kept>>,
}

impl SignInTickets {
    /// Builds the use case, with no ticket issued.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            tokens: deps.tokens.clone(),
            hasher: deps.hasher.clone(),
            opening: OpenUiSession::new(deps),
            kept: Mutex::default(),
        }
    }

    /// Issues a ticket that signs a browser in as `actor`, and ends the one they had.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration, which has no browser session.
    pub fn issue(&self, actor: &Actor) -> Result<IssuedTicket, AppError> {
        actor.require_person()?;
        let expires_at = self.clock.now() + TICKET_LIFETIME;
        let ticket = self.tokens.generate();
        let kept = Kept {
            ticket: self.hasher.hash(&ticket),
            token: actor.token.clone(),
            expires_at,
        };
        self.lock().insert((actor.project, actor.member), kept);
        Ok(IssuedTicket { ticket, expires_at })
    }

    /// Whom the ticket of this text signs in. Looking uses nothing up.
    ///
    /// # Errors
    /// [`AppError::SignIn`] when it signs nobody in; [`AppError::Store`] when the store fails.
    pub async fn look(&self, ticket: &str) -> Result<Actor, AppError> {
        let ticket = self.hash(ticket)?;
        let mut tx = self.store.read().await?;
        self.member(&mut *tx, &ticket, self.clock.now()).await
    }

    /// Signs a browser in with the ticket of this text, which signs nobody in again. `held` is the id of
    /// the session the browser has, if it sent one, and `stays_signed_in` the member that session belongs
    /// to, unless they agreed to be signed out.
    ///
    /// # Errors
    /// [`AppError::SignIn`] when the ticket signs nobody in, or when another member stays signed in, which
    /// leaves the ticket as it is; [`AppError::Store`] when the store fails.
    pub async fn exchange(
        &self,
        ticket: &str,
        held: Option<&str>,
        stays_signed_in: Option<InProject<MemberId>>,
    ) -> Result<OpenedUiSession, AppError> {
        let ticket = self.hash(ticket)?;
        let now = self.clock.now();
        let mut tx = self.store.begin().await?;
        let actor = self.member(&mut *tx, &ticket, now).await?;
        let is_theirs = |held: InProject<MemberId>| {
            (held.project, held.record) == (actor.project, actor.member)
        };
        if !stays_signed_in.is_none_or(is_theirs) {
            return Err(SignInRefused::SignedInAlready.into());
        }
        self.take(&ticket)?;
        self.opening.open_in(tx, actor, held, now).await
    }

    /// Forgets the tickets whose time ran out. How many those were.
    pub fn forget(&self) -> usize {
        let now = self.clock.now();
        let mut kept = self.lock();
        let before = kept.len();
        kept.retain(|_, one| now < one.expires_at);
        before - kept.len()
    }

    fn hash(&self, ticket: &str) -> Result<TokenHash, AppError> {
        let ticket = SecretToken::parse(ticket).map_err(|_| gone())?;
        Ok(self.hasher.hash(&ticket))
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<(ProjectId, MemberId), Kept>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whom a ticket signs in at `now`.
    async fn member(
        &self,
        tx: &mut dyn Tx,
        ticket: &TokenHash,
        now: OffsetDateTime,
    ) -> Result<Actor, AppError> {
        let token = self
            .lock()
            .values()
            .find(|one| one.ticket == *ticket && now < one.expires_at)
            .map(|one| one.token.clone())
            .ok_or_else(gone)?;
        match authenticate_hash_in(tx, token, now).await {
            Err(AppError::Unauthorized) => Err(gone()),
            found => found,
        }
    }

    /// Takes a ticket out, for the one who signs in with it.
    fn take(&self, ticket: &TokenHash) -> Result<(), AppError> {
        let mut kept = self.lock();
        let before = kept.len();
        kept.retain(|_, one| one.ticket != *ticket);
        if kept.len() < before {
            Ok(())
        } else {
            Err(gone())
        }
    }
}

/// The one answer to every ticket that signs nobody in.
fn gone() -> AppError {
    SignInRefused::TicketGone.into()
}

#[cfg(test)]
#[path = "sign_in_tickets_tests.rs"]
mod tests;
