//! The members' stored tokens, as the adapter of the tracker asks for them.

use std::sync::Arc;

use async_trait::async_trait;
use time::{Duration, OffsetDateTime};

use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::member::ExternalLogin;
use yw_domain::message::{Author, Importance, Recipients};

use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{
    Clock, CredentialsError, EventNotifier, IdGen, RefusedReason, Store, StoredTrackerToken,
    TokenOwner, TokenRefusal, TokenStamp, TrackerCredentials, TrackerTokens, UsableToken,
};
use crate::use_cases::writing::{Posted, SystemPost, system_body};
use crate::work::Work;

/// How long after a token's last recorded use a use is recorded again.
pub(super) const USE_RECORDED_EVERY: Duration = Duration::minutes(1);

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
pub(super) const fn refused_sentence(reason: RefusedReason) -> &'static str {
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
pub(super) fn credentials_error(error: AppError) -> CredentialsError {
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
