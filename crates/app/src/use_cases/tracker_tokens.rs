//! Members' tokens for the outside tracker: a member stores, reads and clears their own, an admin
//! sees where every member's stands, and the rest of yw reads a member's usable token through
//! [`StoredCredentials`].

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use time::{Duration, OffsetDateTime};

use yw_domain::handle::Handle;
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::member::ExternalLogin;
use yw_domain::message::{Author, Importance, Recipients};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, TrackerTokenRefused};
use crate::outbox;
use crate::ports::{
    Clock, CredentialsError, EventNotifier, IdGen, KeyId, RefusedReason, Store, StoreError,
    StoredTrackerToken, TokenOwner, TokenRefusal, TokenStamp, TrackerCredentials, TrackerTokens,
    UsableToken, VerifyError,
};
use crate::tracker_token::{TrackerToken, missing_scopes};
use crate::use_cases::writing::{Posted, SystemPost, system_body};
use crate::work::Work;

/// How long after a token's last recorded use a use is recorded again.
const USE_RECORDED_EVERY: Duration = Duration::minutes(1);

/// Where a member's token stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenState {
    /// They store none.
    None,
    /// It is stored and usable.
    Usable,
    /// GitHub refused it, or said it may not do what was asked.
    Refused,
    /// It does not open: it was stored under another key, or changed since. It must be set
    /// again.
    SetAgain,
}

impl TokenState {
    /// Its stable name, as answers show it.
    pub const fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Usable => "usable",
            Self::Refused => "refused",
            Self::SetAgain => "set_again",
        }
    }

    /// Where `stored` stands, the server sealing under `key`: a token under another key, or one
    /// found not to open, must be set again.
    fn of(stored: Option<&StoredTrackerToken>, key: KeyId) -> Self {
        let Some(stored) = stored else {
            return Self::None;
        };
        let unreadable = stored.sealed.key != key
            || stored
                .refused
                .is_some_and(|refusal| refusal.reason == RefusedReason::Unreadable);
        if unreadable {
            Self::SetAgain
        } else if stored.refused.is_some() {
            Self::Refused
        } else {
            Self::Usable
        }
    }
}

/// What a member may know of their own token: never the token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenStatus {
    /// Where it stands.
    pub state: TokenState,
    /// The GitHub login it signs in as.
    pub login: Option<ExternalLogin>,
    /// Its scopes as GitHub reported them; `None` when it reports none or there is no token.
    pub scopes: Option<Vec<String>>,
    /// When it was set.
    pub set_at: Option<OffsetDateTime>,
    /// When it was last used.
    pub last_used_at: Option<OffsetDateTime>,
    /// When it was found not usable, and why.
    pub refused: Option<TokenRefusal>,
}

impl TokenStatus {
    fn of(stored: Option<StoredTrackerToken>, key: KeyId) -> Self {
        let state = TokenState::of(stored.as_ref(), key);
        match stored {
            None => Self {
                state,
                login: None,
                scopes: None,
                set_at: None,
                last_used_at: None,
                refused: None,
            },
            Some(stored) => Self {
                state,
                login: Some(stored.login),
                scopes: stored.scopes,
                set_at: Some(stored.set_at),
                last_used_at: stored.last_used_at,
                refused: stored.refused,
            },
        }
    }
}

/// Where one member's token stands, as an admin sees it: never the token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenLine {
    /// The member.
    pub handle: Handle,
    /// The GitHub login their token signs in as.
    pub login: Option<ExternalLogin>,
    /// Where it stands.
    pub state: TokenState,
}

/// Stores the token a member gives, once GitHub says whose it is: GitHub is asked before any
/// transaction opens, so a slow GitHub holds no lock. A token GitHub refuses, one that reports
/// its scopes and lacks `repo` or `project`, one of a login another member of the project stores
/// or is known by, and one of another login than the member is known by, are refused and nothing
/// is stored. A member known by no login is known by the token's from then on. The new token
/// replaces the one they had, with its use and refusal.
pub struct SetTrackerToken {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    tracker: TrackerTokens,
}

impl SetTrackerToken {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            tracker: deps.tracker_tokens.clone(),
        }
    }

    /// Stores `token` as the actor's.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::TrackerToken`] when the server
    /// keeps no tokens or refuses this one as above; [`AppError::TokenSeal`] when it cannot be
    /// encrypted; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        token: TrackerToken,
    ) -> Result<TokenStatus, AppError> {
        actor.require_person()?;
        let tools = self.tracker.tools().map_err(TrackerTokenRefused::Off)?;
        let verified = tools
            .verifier
            .whoami(&token)
            .await
            .map_err(|error| match error {
                VerifyError::Refused => TrackerTokenRefused::Refused,
                VerifyError::Unreachable(source) => {
                    tracing::warn!(error = %source, "GitHub could not be reached to check a token");
                    TrackerTokenRefused::Unavailable
                }
            })?;
        let missing = missing_scopes(verified.scopes.as_deref());
        if !missing.is_empty() {
            return Err(TrackerTokenRefused::ScopeMissing { missing }.into());
        }
        let owner = TokenOwner {
            project: actor.project,
            member: actor.member,
        };
        let sealed = tools
            .sealer
            .seal(&token, owner)
            .map_err(AppError::TokenSeal)?;
        drop(token);
        let login = verified.login;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let members = work.members(actor.project).await?;
        let known_by_another = members.iter().any(|member| {
            member.id != actor.member
                && member.is_present()
                && member
                    .external_login
                    .as_ref()
                    .is_some_and(|known| known.is_same_as(&login))
        });
        let stored_by_another = work
            .tracker_token_holder(actor.project, &login)
            .await?
            .is_some_and(|holder| holder != actor.member);
        if known_by_another || stored_by_another {
            return Err(TrackerTokenRefused::LoginTaken { login }.into());
        }
        let recorded = members
            .iter()
            .find(|member| member.id == actor.member)
            .and_then(|member| member.external_login.clone());
        match recorded {
            Some(recorded) if !recorded.is_same_as(&login) => {
                return Err(TrackerTokenRefused::LoginMismatch { login, recorded }.into());
            }
            Some(_) => {}
            None => {
                work.set_external_login(actor.project, actor.member, &login)
                    .await?;
            }
        }
        let stored = StoredTrackerToken {
            member: actor.member,
            sealed,
            login: login.clone(),
            scopes: verified.scopes,
            set_at: self.clock.now(),
            last_used_at: None,
            refused: None,
        };
        work.put_tracker_token(actor.project, &stored)
            .await
            .map_err(|error| match error {
                StoreError::Duplicate => TrackerTokenRefused::LoginTaken { login }.into(),
                other
                @ (StoreError::Corrupt { .. } | StoreError::Busy | StoreError::Backend(_)) => {
                    AppError::Store(other)
                }
            })?;
        outbox::requeue_waiting(&mut *work, actor.project, actor.member, stored.set_at).await?;
        work.commit_quietly().await?;
        Ok(TokenStatus::of(Some(stored), tools.sealer.key()))
    }
}

/// Deletes the token a member stores, also where their project moved to another server: the
/// encrypted token stays there beside the key that opens it, so its owner can still withdraw it.
pub struct ClearTrackerToken {
    store: Arc<dyn Store>,
    tracker: TrackerTokens,
}

impl ClearTrackerToken {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            tracker: deps.tracker_tokens.clone(),
        }
    }

    /// Deletes the actor's token; `true` when they had one.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::TrackerToken`] when the server
    /// keeps no tokens; [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor) -> Result<bool, AppError> {
        actor.require_person()?;
        self.tracker.tools().map_err(TrackerTokenRefused::Off)?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let removed = work
            .delete_tracker_token(actor.project, actor.member)
            .await?;
        work.commit_despite_move().await?;
        Ok(removed)
    }
}

/// Where a member's own token stands.
pub struct ReadTrackerToken {
    store: Arc<dyn Store>,
    tracker: TrackerTokens,
}

impl ReadTrackerToken {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            tracker: deps.tracker_tokens.clone(),
        }
    }

    /// Where the actor's token stands.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::TrackerToken`] when the server
    /// keeps no tokens; [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor) -> Result<TokenStatus, AppError> {
        actor.require_person()?;
        let tools = self.tracker.tools().map_err(TrackerTokenRefused::Off)?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let stored = work.tracker_token(actor.project, actor.member).await?;
        Ok(TokenStatus::of(stored, tools.sealer.key()))
    }
}

/// Where every person's token stands in a project, for an admin of it.
pub struct ListTrackerTokens {
    store: Arc<dyn Store>,
    tracker: TrackerTokens,
}

impl ListTrackerTokens {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            tracker: deps.tracker_tokens.clone(),
        }
    }

    /// One line for each person in the actor's project, by handle.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless the actor is an admin; [`AppError::TrackerToken`] when the
    /// server keeps no tokens; [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor) -> Result<Vec<TokenLine>, AppError> {
        actor.require_admin()?;
        let tools = self.tracker.tools().map_err(TrackerTokenRefused::Off)?;
        let key = tools.sealer.key();
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let mut tokens: BTreeMap<MemberId, StoredTrackerToken> = work
            .tracker_tokens(actor.project)
            .await?
            .into_iter()
            .map(|token| (token.member, token))
            .collect();
        let members = work.members(actor.project).await?;
        Ok(members
            .into_iter()
            .filter(|member| member.is_present() && member.role.is_person())
            .map(|member| {
                let stored = tokens.remove(&member.id);
                TokenLine {
                    handle: member.handle,
                    state: TokenState::of(stored.as_ref(), key),
                    login: stored.map(|stored| stored.login),
                }
            })
            .collect())
    }
}

/// The members' tokens as the store keeps them, opened with the server's key. A token found not
/// to open is marked so; a token marked not usable, for any reason, is told to its member once,
/// in a message from yw, and is not used again until they store a new one. A refusal marks only
/// the stored token it names, never one stored in its place since. A project that moved to another
/// server has neither a refusal nor a use of its tokens recorded.
pub struct StoredCredentials {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    tracker: TrackerTokens,
}

impl StoredCredentials {
    /// The tokens of `deps.store`, sealed with `deps.tracker_tokens`.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            tracker: deps.tracker_tokens.clone(),
        }
    }

    async fn stored(
        &self,
        project: ProjectId,
        member: MemberId,
    ) -> Result<Option<StoredTrackerToken>, CredentialsError> {
        let mut tx = self.store.read().await?;
        Ok(tx.tracker_token(project, member).await?)
    }

    /// Marks the token `used` as not usable and tells the member, once. A project that moved to
    /// another server keeps its token unmarked and tells nobody: whoever asked for the token goes
    /// on without one.
    async fn refuse(
        &self,
        project: ProjectId,
        member: MemberId,
        used: &TokenStamp,
        refusal: TokenRefusal,
    ) -> Result<(), AppError> {
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        let newly = work
            .mark_tracker_token_refused(project, member, used, &refusal)
            .await?;
        if newly {
            SystemPost {
                ids: Posted::next(&*self.ids),
                subject: "Your GitHub token needs replacing".to_owned(),
                item: None,
                on_behalf_of: Author::System,
                to: Recipients::Members([member].into()),
                body: system_body(refused_sentence(refusal.reason), None)?,
                importance: Importance::High,
                ack_required: false,
            }
            .send(&mut work, self.clock.now())
            .await?;
        }
        work.commit_reading(&*self.notifier).await
    }
}

/// What yw tells a member whose token is marked not usable for `reason`.
const fn refused_sentence(reason: RefusedReason) -> &'static str {
    match reason {
        RefusedReason::Refused => {
            "GitHub refused the token you stored in yw, so nothing yw does on GitHub in your name \
             runs until you store a new one: run yw tracker token set, or yw tracker token set \
             --from-gh."
        }
        RefusedReason::MissingPermission => {
            "GitHub took the token you stored in yw but said it may not do what yw asked, so \
             nothing yw does on GitHub in your name runs until you store one that may: give it \
             the repo and project scopes (gh auth refresh -s repo,project), then run yw tracker \
             token set."
        }
        RefusedReason::Unreadable => {
            "The token you stored in yw can no longer be read, because the server's key changed, \
             so nothing yw does on GitHub in your name runs until you store it again: run yw \
             tracker token set."
        }
    }
}

/// A failure while marking or telling, as the credentials port reports it.
fn credentials_error(error: AppError) -> CredentialsError {
    if let AppError::Store(error) = error {
        CredentialsError::Store(error)
    } else {
        CredentialsError::Telling(Box::new(error))
    }
}

#[async_trait]
impl TrackerCredentials for StoredCredentials {
    async fn usable_token(
        &self,
        project: ProjectId,
        member: MemberId,
    ) -> Result<Option<UsableToken>, CredentialsError> {
        let Ok(tools) = self.tracker.tools() else {
            return Ok(None);
        };
        let Some(stored) = self.stored(project, member).await? else {
            return Ok(None);
        };
        if stored.refused.is_some() {
            return Ok(None);
        }
        let owner = TokenOwner { project, member };
        let stamp = TokenStamp::of(&stored.sealed);
        let opened = (stored.sealed.key == tools.sealer.key())
            .then(|| tools.sealer.open(&stored.sealed, owner))
            .flatten();
        let Some(token) = opened else {
            let refusal = TokenRefusal {
                at: self.clock.now(),
                reason: RefusedReason::Unreadable,
            };
            self.refuse(project, member, &stamp, refusal)
                .await
                .map_err(credentials_error)?;
            return Ok(None);
        };
        Ok(Some(UsableToken { token, stamp }))
    }

    async fn login_of(
        &self,
        project: ProjectId,
        member: MemberId,
    ) -> Result<Option<ExternalLogin>, CredentialsError> {
        Ok(self
            .stored(project, member)
            .await?
            .map(|stored| stored.login))
    }

    async fn mark_token_refused(
        &self,
        project: ProjectId,
        member: MemberId,
        used: &TokenStamp,
        at: OffsetDateTime,
        reason: RefusedReason,
    ) -> Result<(), CredentialsError> {
        self.refuse(project, member, used, TokenRefusal { at, reason })
            .await
            .map_err(credentials_error)
    }

    async fn mark_used(
        &self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> Result<(), CredentialsError> {
        let Some(stored) = self.stored(project, member).await? else {
            return Ok(());
        };
        let recent = stored
            .last_used_at
            .is_some_and(|last| at - last < USE_RECORDED_EVERY);
        if recent {
            return Ok(());
        }
        let mut work = Work::adopt(self.store.begin().await?, project);
        work.mark_tracker_token_used(project, member, at).await?;
        work.commit_reading_quietly()
            .await
            .map_err(credentials_error)
    }
}

#[cfg(test)]
mod tests;
