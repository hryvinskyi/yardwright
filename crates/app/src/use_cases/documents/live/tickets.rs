//! Letting a program in to write live with a ticket: one that opens a connection can send no token with it when
//! it runs in a browser.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use time::{Duration, OffsetDateTime};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, TokenGenerator, TokenHasher};
use crate::token::{SecretToken, TokenHash};
use crate::use_cases::{IssuedTicket, SignedIn};

/// How long a ticket lets somebody in.
const LIFETIME: Duration = Duration::seconds(30);

/// How many unused tickets a member has at most. The oldest one goes when another is issued.
const MOST_OF_MEMBER: usize = 16;

struct Kept {
    by: SignedIn,
    expires_at: OffsetDateTime,
}

/// Issues tickets that each let their holder in once, soon after. They are kept in memory alone.
pub struct LiveTickets {
    clock: Arc<dyn Clock>,
    tokens: Arc<dyn TokenGenerator>,
    hasher: Arc<dyn TokenHasher>,
    kept: Mutex<HashMap<TokenHash, Kept>>,
}

impl LiveTickets {
    /// Builds the use case, with no ticket issued.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            clock: deps.clock.clone(),
            tokens: deps.tokens.clone(),
            hasher: deps.hasher.clone(),
            kept: Mutex::default(),
        }
    }

    /// Issues a ticket for `actor`, who came in the browser session with the secret `session`, if in any.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Unauthorized`] when that is no secret.
    pub fn issue(&self, actor: &Actor, session: Option<&str>) -> Result<IssuedTicket, AppError> {
        actor.require_person()?;
        let session = session.map(|secret| self.hash(secret).ok_or(AppError::Unauthorized));
        let by = SignedIn {
            actor: actor.clone(),
            session: session.transpose()?,
        };
        let now = self.clock.now();
        let ticket = self.tokens.generate();
        let expires_at = now + LIFETIME;
        let mut kept = self.lock();
        kept.retain(|_, one| now < one.expires_at);
        let is_theirs = |one: &Kept| {
            (one.by.actor.project, one.by.actor.member) == (actor.project, actor.member)
        };
        let theirs = kept.iter().filter(|(_, one)| is_theirs(one));
        if theirs.clone().count() >= MOST_OF_MEMBER {
            let oldest = theirs.min_by_key(|(_, one)| one.expires_at);
            if let Some(oldest) = oldest.map(|(hash, _)| hash.clone()) {
                kept.remove(&oldest);
            }
        }
        kept.insert(self.hasher.hash(&ticket), Kept { by, expires_at });
        Ok(IssuedTicket { ticket, expires_at })
    }

    /// Whom the ticket of this text lets in, now and never again; nobody when it is none.
    pub fn take(&self, ticket: &str) -> Option<SignedIn> {
        let kept = self.lock().remove(&self.hash(ticket)?)?;
        (self.clock.now() < kept.expires_at).then_some(kept.by)
    }

    fn hash(&self, secret: &str) -> Option<TokenHash> {
        let secret = SecretToken::parse(secret).ok()?;
        Some(self.hasher.hash(&secret))
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<TokenHash, Kept>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::use_cases::testing::Env;

    #[tokio::test]
    async fn a_ticket_lets_its_holder_in_once_and_soon() {
        let env = Env::new().await;
        let tickets = LiveTickets::new(&env.deps);
        let issue = || {
            let issued = tickets.issue(&env.alice.actor, None).unwrap();
            issued.ticket.expose().to_owned()
        };
        let ticket = issue();
        let by = tickets.take(&ticket).unwrap();
        assert_eq!(by.actor.member, env.alice.actor.member);
        assert_eq!(tickets.take(&ticket), None);

        let late = issue();
        env.advance(LIFETIME);
        assert_eq!(tickets.take(&late), None);
        assert_eq!(tickets.take("no ticket"), None);
    }

    #[tokio::test]
    async fn a_member_who_asks_for_many_tickets_keeps_the_newest_ones() {
        let env = Env::new().await;
        let tickets = LiveTickets::new(&env.deps);
        let mut issued = Vec::new();
        for _ in 0..=MOST_OF_MEMBER {
            issued.push(tickets.issue(&env.alice.actor, None).unwrap().ticket);
            env.advance(Duration::seconds(1));
        }
        let taken: Vec<bool> = issued
            .iter()
            .map(|ticket| tickets.take(ticket.expose()).is_some())
            .collect();
        assert_eq!(taken.iter().filter(|taken| !**taken).count(), 1);
        assert!(!taken[0]);
    }
}
