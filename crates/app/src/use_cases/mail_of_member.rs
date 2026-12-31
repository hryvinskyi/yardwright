//! The mail address a member is reached at, as they see to it in the browser, and whether a link sent there
//! signs them in.

use std::sync::Arc;

use yw_domain::notify::ChannelKind;
use yw_domain::sign_in::is_recent;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, SignInRefused};
use crate::ports::{Clock, Store, TokenHasher};
use crate::records::{ChannelRecord, ChannelState};
use crate::token::SecretToken;
use crate::use_cases::{
    ChannelSet, ChannelStanding, ConfirmedChannel, ManageChannels, SignInByMail,
};
use crate::work::Work;

/// A member's mail address as their settings show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberMail {
    /// Whether members can sign in by mail here.
    pub offered: bool,
    /// Where the address stands; `None` when there is none.
    pub standing: Option<ChannelStanding>,
    /// Whether the person signed in so lately that they may set the address or allow the sign-in.
    pub may_change: bool,
}

/// Has a member see to their mail address in the browser. It is the one that yw tells them through of what
/// waits; a new one, and one that is removed, takes away that a link signs them in.
///
/// Setting the address and allowing the sign-in are for a person who proved lately who they are: somebody
/// else at a browser left open would let themself in for good. Taking either back is always possible.
pub struct MailOfMember {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hasher: Arc<dyn TokenHasher>,
    channels: ManageChannels,
    offered: bool,
}

impl MailOfMember {
    /// Builds the use case.
    pub fn new(deps: &Dependencies, by_mail: &SignInByMail) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hasher: deps.hasher.clone(),
            channels: ManageChannels::new(deps),
            offered: by_mail.is_offered(),
        }
    }

    /// The caller's address, for the browser session of this id.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn read(&self, actor: &Actor, session: &str) -> Result<MemberMail, AppError> {
        let channels = self.channels.list(actor).await?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        Ok(MemberMail {
            offered: self.offered,
            standing: channels
                .into_iter()
                .find(|channel| channel.kind == ChannelKind::Email)
                .and_then(|channel| channel.standing),
            may_change: self.signed_in_lately(&mut work, actor, session).await?,
        })
    }

    /// Sets the caller's address in place of the one they had, and sends a code there.
    ///
    /// # Errors
    /// [`AppError::ChannelUnavailable`] where members cannot sign in by mail; [`AppError::SignIn`] when the
    /// person signed in too long ago; otherwise as [`ManageChannels::set`].
    pub async fn set_address(
        &self,
        actor: &Actor,
        session: &str,
        address: &str,
    ) -> Result<ChannelSet, AppError> {
        self.require_offered()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        self.require_lately(&mut work, actor, session).await?;
        drop(work);
        self.channels
            .set(actor, ChannelKind::Email, Some(address))
            .await
    }

    /// Confirms the address with the code sent there.
    ///
    /// # Errors
    /// As [`ManageChannels::confirm`].
    pub async fn confirm(&self, actor: &Actor, code: &str) -> Result<ConfirmedChannel, AppError> {
        self.channels.confirm(actor, code).await
    }

    /// Lets a link sent to the caller's address sign a browser in as them, or no longer. Whoever is signed
    /// in stays so.
    ///
    /// # Errors
    /// To allow it: [`AppError::ChannelUnavailable`] where members cannot sign in by mail;
    /// [`AppError::SignIn`] when the person signed in too long ago or has no confirmed address;
    /// [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`] when the project takes no changes. For both:
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn allow(
        &self,
        actor: &Actor,
        session: &str,
        signs_in: bool,
    ) -> Result<(), AppError> {
        actor.require_person()?;
        if signs_in {
            self.require_offered()?;
        }
        let mut work = Work::begin_for(&*self.store, actor).await?;
        if signs_in {
            self.require_lately(&mut work, actor, session).await?;
        }
        let channels = work.channels_of(actor.project, actor.member).await?;
        let changed = channels
            .into_iter()
            .filter(|channel| channel.kind == ChannelKind::Email)
            .find_map(|channel| allowing(channel, signs_in));
        match changed {
            Some(channel) => work.put_channel(actor.project, &channel).await?,
            None if signs_in => return Err(SignInRefused::NoAddress.into()),
            None => return Ok(()),
        }
        if signs_in {
            work.commit_quietly().await
        } else {
            work.commit_despite_move().await
        }
    }

    /// Removes the caller's address; answers whether there was one.
    ///
    /// # Errors
    /// As [`ManageChannels::remove`].
    pub async fn remove(&self, actor: &Actor) -> Result<bool, AppError> {
        self.channels.remove(actor, ChannelKind::Email).await
    }

    fn require_offered(&self) -> Result<(), AppError> {
        self.offered
            .then_some(())
            .ok_or(AppError::ChannelUnavailable)
    }

    async fn require_lately(
        &self,
        work: &mut Work,
        actor: &Actor,
        session: &str,
    ) -> Result<(), AppError> {
        self.signed_in_lately(work, actor, session)
            .await?
            .then_some(())
            .ok_or_else(|| SignInRefused::SignInAgain.into())
    }

    /// Whether the session of this id is the caller's and its person proved lately who they are.
    async fn signed_in_lately(
        &self,
        work: &mut Work,
        actor: &Actor,
        session: &str,
    ) -> Result<bool, AppError> {
        let Ok(secret) = SecretToken::parse(session) else {
            return Ok(false);
        };
        let now = self.clock.now();
        let found = work.ui_session(&self.hasher.hash(&secret)).await?;
        Ok(found.is_some_and(|found| {
            (found.project, found.record.member) == (actor.project, actor.member)
                && is_recent(found.record.proved_at, now)
        }))
    }
}

/// The confirmed channel with this wish of its member; `None` for one that is not confirmed.
fn allowing(channel: ChannelRecord, signs_in: bool) -> Option<ChannelRecord> {
    let ChannelState::Confirmed { address, at, .. } = channel.state else {
        return None;
    };
    Some(ChannelRecord {
        state: ChannelState::Confirmed {
            address,
            at,
            signs_in,
        },
        ..channel
    })
}

#[cfg(test)]
#[path = "mail_of_member_tests.rs"]
mod tests;
