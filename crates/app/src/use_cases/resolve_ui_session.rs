//! Recognising a signed-in browser.

use std::sync::Arc;

use time::OffsetDateTime;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, Store, TokenHasher, Tx};
use crate::records::{InProject, MemberRecord, UiSessionRecord};
use crate::token::{SecretToken, TokenHash};
use crate::use_cases::authenticate::is_there;
use crate::use_cases::open_ui_session::UI_SESSION_LIFETIME;
use crate::work::Work;

/// Finds the person a browser session belongs to and moves its end to [`UI_SESSION_LIFETIME`] from
/// now. A session that expired, whose token was revoked, or whose member is gone or was removed is
/// refused and removed. One of a project whose time ran out is refused and stays: the project may
/// still be kept.
pub struct ResolveUiSession {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hasher: Arc<dyn TokenHasher>,
}

impl ResolveUiSession {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hasher: deps.hasher.clone(),
        }
    }

    /// Resolves the session id the browser sent.
    ///
    /// # Errors
    /// [`AppError::Unauthorized`] for every way the session can fail; [`AppError::Store`] when the
    /// store fails.
    pub async fn execute(&self, secret: &str) -> Result<Actor, AppError> {
        let hash = self.hash(secret)?;
        let now = self.clock.now();
        let mut tx = self.store.begin().await?;
        let found = session_of(&mut *tx, &hash, now).await?;
        let project = found.project;
        let mut work = Work::adopt(tx, project);
        let Some(actor) = signed_in(&mut work, &found.record, now).await? else {
            work.delete_ui_session(project, &hash).await?;
            work.commit_despite_move().await?;
            return Err(AppError::Unauthorized);
        };
        work.extend_ui_session(project, &hash, now + UI_SESSION_LIFETIME)
            .await?;
        work.commit_despite_move().await?;
        Ok(actor)
    }

    /// Finds the person as [`ResolveUiSession::execute`] does and writes nothing: the session ends
    /// when it would have ended. For what a page asks for many times over, such as its pictures.
    ///
    /// # Errors
    /// As [`ResolveUiSession::execute`].
    pub async fn look(&self, secret: &str) -> Result<Actor, AppError> {
        let hash = self.hash(secret)?;
        let now = self.clock.now();
        let mut tx = self.store.read().await?;
        let found = session_of(&mut *tx, &hash, now).await?;
        let mut work = Work::adopt(tx, found.project);
        signed_in(&mut work, &found.record, now)
            .await?
            .ok_or(AppError::Unauthorized)
    }

    fn hash(&self, secret: &str) -> Result<TokenHash, AppError> {
        let secret = SecretToken::parse(secret).map_err(|_| AppError::Unauthorized)?;
        Ok(self.hasher.hash(&secret))
    }
}

/// The session of this id, expired or not, of a project that is there at `now`.
async fn session_of(
    tx: &mut dyn Tx,
    hash: &TokenHash,
    now: OffsetDateTime,
) -> Result<InProject<UiSessionRecord>, AppError> {
    let found = tx.ui_session(hash).await?.ok_or(AppError::Unauthorized)?;
    if is_there(tx, found.project, now).await? {
        Ok(found)
    } else {
        Err(AppError::Unauthorized)
    }
}

/// The member a session of the project signs in at `now`; nobody once it expired, its token was
/// revoked, or the member is gone or was removed.
async fn signed_in(
    work: &mut Work,
    session: &UiSessionRecord,
    now: OffsetDateTime,
) -> Result<Option<Actor>, AppError> {
    let project = work.project_id();
    let token = work.token_by_hash(&session.token).await?;
    let token = token.filter(|token| token.project == project && token.record.is_active());
    if token.is_none() || session.expires_at < now {
        return Ok(None);
    }
    let member = work.member(project, session.member).await?;
    Ok(member.filter(MemberRecord::is_present).map(|member| Actor {
        project,
        member: member.id,
        role: member.role,
        token: session.token.clone(),
    }))
}

/// Whether the browser session of this hash signs in `actor` at `now`.
pub(crate) async fn session_signs_in(
    work: &mut Work,
    hash: &TokenHash,
    actor: &Actor,
    now: OffsetDateTime,
) -> Result<bool, AppError> {
    let project = work.project_id();
    let found = work.ui_session(hash).await?;
    let Some(found) = found.filter(|found| found.project == project) else {
        return Ok(false);
    };
    let who = signed_in(work, &found.record, now).await?;
    Ok(who.is_some_and(|who| who.member == actor.member && who.token == actor.token))
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::*;
    use crate::token::TokenPrefix;
    use crate::use_cases::testing::{Env, START};
    use crate::use_cases::{
        CreateMember, CreateMemberInput, OpenUiSession, OpenedUiSession, RevokeToken,
    };

    async fn sign_in(env: &Env) -> (OpenedUiSession, TokenPrefix) {
        let created = CreateMember::new(&env.deps)
            .execute(
                &env.alice.actor,
                CreateMemberInput {
                    member: crate::use_cases::testing::new_member("carol"),
                    role: yw_domain::member::Role::Member,
                },
            )
            .await
            .unwrap();
        let opened = OpenUiSession::new(&env.deps)
            .execute(created.token.expose(), None)
            .await
            .unwrap();
        (opened, created.token.prefix())
    }

    async fn stored_end(env: &Env, opened: &OpenedUiSession) -> Option<time::OffsetDateTime> {
        let hash = env.deps.hasher.hash(&opened.secret);
        let mut tx = env.deps.store.begin().await.unwrap();
        tx.ui_session(&hash)
            .await
            .unwrap()
            .map(|found| found.record.expires_at)
    }

    #[tokio::test]
    async fn each_use_moves_the_end_of_the_session() {
        let env = Env::new().await;
        let (opened, _) = sign_in(&env).await;
        env.advance(Duration::hours(11));
        let resolve = ResolveUiSession::new(&env.deps);
        resolve.execute(opened.secret.expose()).await.unwrap();
        assert_eq!(
            stored_end(&env, &opened).await,
            Some(START + Duration::hours(11) + UI_SESSION_LIFETIME)
        );
        env.advance(Duration::hours(11));
        assert!(resolve.execute(opened.secret.expose()).await.is_ok());
    }

    #[tokio::test]
    async fn a_look_finds_the_same_person_and_leaves_the_session_as_it_was() {
        let env = Env::new().await;
        let (opened, prefix) = sign_in(&env).await;
        let resolve = ResolveUiSession::new(&env.deps);
        env.advance(UI_SESSION_LIFETIME);
        let looked = resolve.look(opened.secret.expose()).await.unwrap();
        let end = stored_end(&env, &opened).await;
        assert_eq!(end, Some(START + UI_SESSION_LIFETIME));
        env.advance(Duration::seconds(1));
        let late = resolve.look(opened.secret.expose()).await;
        assert!(matches!(late, Err(AppError::Unauthorized)));
        env.advance(Duration::seconds(-1));
        let resolved = resolve.execute(opened.secret.expose()).await.unwrap();
        assert_eq!(looked.member, resolved.member);
        RevokeToken::new(&env.deps)
            .execute(&env.alice.actor, prefix)
            .await
            .unwrap();
        let revoked = resolve.look(opened.secret.expose()).await;
        assert!(matches!(revoked, Err(AppError::Unauthorized)));
    }

    #[tokio::test]
    async fn an_expired_session_is_refused_and_removed() {
        let env = Env::new().await;
        let (opened, _) = sign_in(&env).await;
        env.advance(UI_SESSION_LIFETIME + Duration::seconds(1));
        let error = ResolveUiSession::new(&env.deps)
            .execute(opened.secret.expose())
            .await
            .unwrap_err();
        assert!(matches!(error, AppError::Unauthorized));
        assert_eq!(stored_end(&env, &opened).await, None);
    }

    #[tokio::test]
    async fn a_session_that_expired_is_refused_as_ended_where_the_project_moved_too() {
        let env = Env::new().await;
        let (opened, _) = sign_in(&env).await;
        env.advance(UI_SESSION_LIFETIME + Duration::seconds(1));
        env.move_away(None).await;
        let error = ResolveUiSession::new(&env.deps)
            .execute(opened.secret.expose())
            .await
            .unwrap_err();
        assert!(matches!(error, AppError::Unauthorized), "{error:?}");
        assert_eq!(stored_end(&env, &opened).await, None);
    }

    #[tokio::test]
    async fn revoking_the_token_ends_the_sessions_it_opened() {
        let env = Env::new().await;
        let (opened, prefix) = sign_in(&env).await;
        RevokeToken::new(&env.deps)
            .execute(&env.alice.actor, prefix)
            .await
            .unwrap();
        let error = ResolveUiSession::new(&env.deps)
            .execute(opened.secret.expose())
            .await
            .unwrap_err();
        assert!(matches!(error, AppError::Unauthorized));
        assert_eq!(stored_end(&env, &opened).await, None);
    }

    #[tokio::test]
    async fn unknown_and_malformed_sessions_are_refused_alike() {
        let env = Env::new().await;
        let resolve = ResolveUiSession::new(&env.deps);
        let unknown = format!("yw_{}", "u".repeat(43));
        for text in ["", "garbage", unknown.as_str()] {
            assert!(matches!(
                resolve.execute(text).await.unwrap_err(),
                AppError::Unauthorized
            ));
        }
    }
}
