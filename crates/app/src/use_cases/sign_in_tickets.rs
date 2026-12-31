//! Signing a browser in with a ticket in place of a token: for a member whose token is at work elsewhere
//! already, such as in their terminal, and for whoever reads the mailbox that a member lets sign them in.
//!
//! The tickets are kept in memory alone: one works for minutes, so a restart of the server ends none that is
//! worth a row in the database, and no copy of the database holds any.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use time::{Duration, OffsetDateTime};

use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::notify::MailAddress;
use yw_domain::project::ProjectSlug;
use yw_domain::sign_in::LINK_LIFETIME;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, SignInRefused};
use crate::ports::{Clock, Store, TokenGenerator, TokenHasher, Tx};
use crate::records::{ChannelState, InProject, TokenRecord};
use crate::token::{SecretToken, TokenHash};
use crate::use_cases::authenticate::authenticate_hash_in;
use crate::use_cases::{OpenUiSession, OpenedUiSession};

/// How long a ticket asked for with a token signs a browser in.
pub const TICKET_LIFETIME: Duration = Duration::minutes(1);

/// A ticket just issued.
#[derive(Debug)]
pub struct IssuedTicket {
    /// The ticket. It is shown once; only its hash is kept.
    pub ticket: SecretToken,
    /// Since when it signs nobody in.
    pub expires_at: OffsetDateTime,
}

/// Where the link with a ticket came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkSource {
    /// Somebody made it who holds a token, as in a terminal.
    Terminal,
    /// It was sent to a mailbox.
    Mail,
}

/// Whom a ticket signs in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LetIn {
    /// Where its link came from.
    pub by: LinkSource,
    /// The members, at least one, of whom the person chooses who they are.
    pub members: Vec<Actor>,
}

/// Which of the members that a ticket signs in the person chose, as they were shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    /// The member.
    pub member: MemberId,
    /// The project they are a member of.
    pub project: ProjectSlug,
}

/// What a ticket proves of whoever holds it.
#[derive(Clone)]
enum Proof {
    /// That it was asked for with a token, whose session it opens.
    Token {
        holder: (ProjectId, MemberId),
        token: TokenHash,
    },
    /// That they read this mailbox.
    Mailbox(MailAddress),
}

impl Proof {
    const fn source(&self) -> LinkSource {
        match self {
            Self::Token { .. } => LinkSource::Terminal,
            Self::Mailbox(_) => LinkSource::Mail,
        }
    }

    /// Whether signing in with a ticket of this proof ends another one.
    fn ends(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Token { holder, .. }, Self::Token { holder: theirs, .. }) => holder == theirs,
            (Self::Mailbox(mailbox), Self::Mailbox(other)) => mailbox == other,
            (Self::Token { .. }, Self::Mailbox(_)) | (Self::Mailbox(_), Self::Token { .. }) => {
                false
            }
        }
    }
}

/// What is kept of a ticket.
struct Kept {
    proof: Proof,
    expires_at: OffsetDateTime,
}

impl Kept {
    const fn of(proof: Proof, issued: &IssuedTicket) -> Self {
        Self {
            proof,
            expires_at: issued.expires_at,
        }
    }
}

/// Issues tickets and signs browsers in with them. A ticket works once.
///
/// One asked for with a token works for a minute, and a newer one of the same member ends it. It is as good
/// as that token: once the token is revoked, or its member or project is gone, it signs nobody in.
///
/// One sent to a mailbox works for [`LINK_LIFETIME`]. Whom it signs in is asked when it is used: the members
/// who let a link to exactly that address sign them in, each with their newest token. Several of one mailbox
/// work side by side, since anybody can have another one sent there; signing in with one ends them all.
///
/// Every ticket that signs nobody in is refused alike, whatever became of it.
pub struct SignInTickets {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    tokens: Arc<dyn TokenGenerator>,
    hasher: Arc<dyn TokenHasher>,
    opening: OpenUiSession,
    /// The tickets, by the hash of each.
    kept: Mutex<HashMap<TokenHash, Kept>>,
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
        let proof = Proof::Token {
            holder: (actor.project, actor.member),
            token: actor.token.clone(),
        };
        let (issued, hash) = self.draw(TICKET_LIFETIME);
        let mut kept = self.lock();
        kept.retain(|_, one| !proof.ends(&one.proof));
        kept.insert(hash, Kept::of(proof, &issued));
        Ok(issued)
    }

    /// Issues a ticket for a link that goes to this mailbox and nowhere else.
    pub(crate) fn issue_to(&self, mailbox: MailAddress) -> IssuedTicket {
        let (issued, hash) = self.draw(LINK_LIFETIME);
        let kept = Kept::of(Proof::Mailbox(mailbox), &issued);
        self.lock().insert(hash, kept);
        issued
    }

    /// Whether a link that went to this mailbox still works.
    pub(crate) fn has_link_to(&self, mailbox: &MailAddress) -> bool {
        let now = self.clock.now();
        let went_there = |one: &Kept| match &one.proof {
            Proof::Mailbox(address) => address == mailbox,
            Proof::Token { .. } => false,
        };
        let kept = self.lock();
        kept.values()
            .any(|one| now < one.expires_at && went_there(one))
    }

    /// Ends a ticket whose link is known to have reached nobody.
    pub(crate) fn withdraw(&self, issued: &IssuedTicket) {
        let hash = self.hasher.hash(&issued.ticket);
        self.lock().remove(&hash);
    }

    /// Whom the ticket of this text signs in. Looking uses nothing up.
    ///
    /// # Errors
    /// [`AppError::SignIn`] when it signs nobody in; [`AppError::Store`] when the store fails.
    pub async fn look(&self, ticket: &str) -> Result<LetIn, AppError> {
        let ticket = self.hash(ticket)?;
        let mut tx = self.store.read().await?;
        self.let_in(&mut *tx, &ticket, self.clock.now()).await
    }

    /// Signs a browser in with the ticket of this text as the member the person chose. The ticket signs
    /// nobody in again. `held` is the id of the session the browser has, if it sent one, and
    /// `stays_signed_in` the member that session belongs to, unless they agreed to be signed out.
    ///
    /// # Errors
    /// [`AppError::SignIn`] when the ticket does not sign that member in, or when another member stays
    /// signed in; either leaves the ticket as it is. [`AppError::Store`] when the store fails.
    pub async fn exchange(
        &self,
        ticket: &str,
        chosen: &Chosen,
        held: Option<&str>,
        stays_signed_in: Option<InProject<MemberId>>,
    ) -> Result<OpenedUiSession, AppError> {
        let ticket = self.hash(ticket)?;
        let now = self.clock.now();
        let mut tx = self.store.begin().await?;
        let LetIn { members, .. } = self.let_in(&mut *tx, &ticket, now).await?;
        let project = tx
            .project_by_slug(&chosen.project)
            .await?
            .ok_or_else(gone)?;
        let actor = members
            .into_iter()
            .find(|one| (one.project, one.member) == (project.id, chosen.member))
            .ok_or_else(gone)?;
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

    /// A new ticket, which nobody keeps yet, and its hash.
    fn draw(&self, lifetime: Duration) -> (IssuedTicket, TokenHash) {
        let expires_at = self.clock.now() + lifetime;
        let ticket = self.tokens.generate();
        let hash = self.hasher.hash(&ticket);
        (IssuedTicket { ticket, expires_at }, hash)
    }

    fn hash(&self, ticket: &str) -> Result<TokenHash, AppError> {
        let ticket = SecretToken::parse(ticket).map_err(|_| gone())?;
        Ok(self.hasher.hash(&ticket))
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<TokenHash, Kept>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whom a ticket signs in at `now`.
    async fn let_in(
        &self,
        tx: &mut dyn Tx,
        ticket: &TokenHash,
        now: OffsetDateTime,
    ) -> Result<LetIn, AppError> {
        let proof = self
            .lock()
            .get(ticket)
            .filter(|one| now < one.expires_at)
            .map(|one| one.proof.clone())
            .ok_or_else(gone)?;
        let members = match &proof {
            Proof::Token { token, .. } => holder_of(tx, token.clone(), now)
                .await?
                .into_iter()
                .collect(),
            Proof::Mailbox(mailbox) => signed_in_by(tx, mailbox, now).await?,
        };
        if members.is_empty() {
            return Err(gone());
        }
        Ok(LetIn {
            by: proof.source(),
            members,
        })
    }

    /// Takes a ticket out, for the one who signs in with it, and those that this ends.
    fn take(&self, ticket: &TokenHash) -> Result<(), AppError> {
        let mut kept = self.lock();
        let used = kept.remove(ticket).ok_or_else(gone)?;
        kept.retain(|_, one| !used.proof.ends(&one.proof));
        Ok(())
    }
}

/// The member that a token of this hash authenticates; nobody when it is out of use.
async fn holder_of(
    tx: &mut dyn Tx,
    token: TokenHash,
    now: OffsetDateTime,
) -> Result<Option<Actor>, AppError> {
    match authenticate_hash_in(tx, token, now).await {
        Ok(actor) => Ok(Some(actor)),
        Err(AppError::Unauthorized) => Ok(None),
        Err(error) => Err(error),
    }
}

/// The members of every project whom a link sent to exactly this address signs in, each with their newest
/// token: one without a token in use is signed in by nothing.
pub(crate) async fn signed_in_by(
    tx: &mut dyn Tx,
    mailbox: &MailAddress,
    now: OffsetDateTime,
) -> Result<Vec<Actor>, AppError> {
    let mut members = Vec::new();
    for InProject { project, record } in tx.channels_signing_in(mailbox).await? {
        let ChannelState::Confirmed { address, .. } = &record.state else {
            continue;
        };
        if address.as_str() != mailbox.as_str() {
            continue;
        }
        let tokens = tx.tokens_of(project, record.member).await?;
        let Some(newest) = tokens.into_iter().rfind(TokenRecord::is_active) else {
            continue;
        };
        let member = holder_of(tx, newest.hash, now).await?;
        members.extend(member.filter(|one| one.role.is_person()));
    }
    Ok(members)
}

/// The one answer to every ticket that signs nobody in.
fn gone() -> AppError {
    SignInRefused::TicketGone.into()
}

#[cfg(test)]
#[path = "sign_in_tickets_tests.rs"]
mod tests;
