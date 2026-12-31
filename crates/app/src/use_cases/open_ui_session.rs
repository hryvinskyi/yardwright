//! Signing in to the browser interface with a token.

use std::sync::Arc;

use time::{Duration, OffsetDateTime};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, Store, TokenGenerator, TokenHasher, Tx};
use crate::records::{InProject, UiSessionRecord};
use crate::token::SecretToken;
use crate::use_cases::authenticate::authenticate_in;
use crate::work::Work;

/// How long a browser session lasts without being used; every use starts the time again.
pub const UI_SESSION_LIFETIME: Duration = Duration::hours(12);

/// The browser session opened.
#[derive(Debug)]
pub struct OpenedUiSession {
    /// The session's id, for the browser's cookie. It is shown once; only its hash is kept.
    pub secret: SecretToken,
    /// Who signed in.
    pub actor: Actor,
    /// When it ends unless used before then.
    pub expires_at: OffsetDateTime,
}

/// Opens a browser session for the person a token authenticates. The session is bound to that
/// token, so revoking the token ends it. A browser that signs in again with the token of its live
/// session keeps that session, since the pages it has open rely on it; one that signs in with another
/// token gives up the session it had, which nobody could end any more. Expired sessions of every
/// project are swept on each sign-in.
pub struct OpenUiSession {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    tokens: Arc<dyn TokenGenerator>,
    hasher: Arc<dyn TokenHasher>,
}

impl OpenUiSession {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            tokens: deps.tokens.clone(),
            hasher: deps.hasher.clone(),
        }
    }

    /// Signs in with the token's text. `held` is the id of the session the browser has, if it sent
    /// one.
    ///
    /// # Errors
    /// [`AppError::Unauthorized`] for every way the token can fail; [`AppError::Forbidden`] for an
    /// integration's token; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        token: &str,
        held: Option<&str>,
    ) -> Result<OpenedUiSession, AppError> {
        let now = self.clock.now();
        let mut tx = self.store.begin().await?;
        let actor = authenticate_in(&mut *tx, &*self.hasher, token, now).await?;
        self.open_in(tx, actor, held, now).await
    }

    /// Signs in as `actor` inside `tx`, which it commits. `held` is the id of the session the browser
    /// has, if it sent one.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub(crate) async fn open_in(
        &self,
        tx: Box<dyn Tx>,
        actor: Actor,
        held: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<OpenedUiSession, AppError> {
        actor.require_person()?;
        let mut work = Work::adopt(tx, actor.project);
        work.delete_expired_ui_sessions(now).await?;
        let expires_at = now + UI_SESSION_LIFETIME;
        let secret = match self.held(&mut work, held).await? {
            Some((kept, found)) if found.record.token == actor.token => {
                work.renew_ui_session(actor.project, &found.record.hash, now, expires_at)
                    .await?;
                kept
            }
            replaced => {
                if let Some((_, found)) = replaced {
                    work.delete_ui_session(found.project, &found.record.hash)
                        .await?;
                }
                self.opened(&mut work, &actor, now, expires_at).await?
            }
        };
        work.commit_despite_move().await?;
        Ok(OpenedUiSession {
            secret,
            actor,
            expires_at,
        })
    }

    /// The secret of a new session for whoever signs in.
    async fn opened(
        &self,
        work: &mut Work,
        actor: &Actor,
        proved_at: OffsetDateTime,
        expires_at: OffsetDateTime,
    ) -> Result<SecretToken, AppError> {
        let secret = self.tokens.generate();
        let record = UiSessionRecord {
            hash: self.hasher.hash(&secret),
            member: actor.member,
            token: actor.token.clone(),
            proved_at,
            expires_at,
        };
        work.insert_ui_session(actor.project, &record).await?;
        Ok(secret)
    }

    /// The live session of the id the browser sent, whichever token opened it.
    async fn held(
        &self,
        work: &mut Work,
        held: Option<&str>,
    ) -> Result<Option<(SecretToken, InProject<UiSessionRecord>)>, AppError> {
        let Some(secret) = held.and_then(|text| SecretToken::parse(text).ok()) else {
            return Ok(None);
        };
        let found = work.ui_session(&self.hasher.hash(&secret)).await?;
        Ok(found.map(|found| (secret, found)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::use_cases::testing::{Env, START};
    use crate::use_cases::{CreateMember, CreateMemberInput, ResolveUiSession};

    #[tokio::test]
    async fn a_person_signs_in_and_the_session_is_bound_to_their_token() {
        let env = Env::new().await;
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
        assert_eq!(opened.actor.member, created.member.id);
        assert_eq!(opened.expires_at, START + UI_SESSION_LIFETIME);
        let hash = env.deps.hasher.hash(&opened.secret);
        let mut tx = env.deps.store.begin().await.unwrap();
        let stored = tx.ui_session(&hash).await.unwrap().unwrap();
        assert_eq!(stored.project, env.project);
        assert_eq!(stored.record.token, opened.actor.token);
        drop(tx);
        let resolved = ResolveUiSession::new(&env.deps)
            .execute(opened.secret.expose())
            .await
            .unwrap();
        assert_eq!(resolved, opened.actor);
    }

    #[tokio::test]
    async fn bad_tokens_and_integrations_cannot_sign_in() {
        let env = Env::new().await;
        let open = OpenUiSession::new(&env.deps);
        assert_eq!(
            open.execute("nope", None).await.unwrap_err().code(),
            "unauthorized"
        );
        let created = CreateMember::new(&env.deps)
            .execute(
                &env.alice.actor,
                CreateMemberInput {
                    member: crate::use_cases::testing::new_member("mirror"),
                    role: yw_domain::member::Role::Importer,
                },
            )
            .await
            .unwrap();
        assert_eq!(
            open.execute(created.token.expose(), None)
                .await
                .unwrap_err()
                .code(),
            "forbidden"
        );
    }

    #[tokio::test]
    async fn a_browser_keeps_its_session_only_when_it_signs_in_again_with_the_same_token() {
        let env = Env::new().await;
        let mut tokens = Vec::new();
        for handle in ["carol", "dave"] {
            let input = CreateMemberInput {
                member: crate::use_cases::testing::new_member(handle),
                role: yw_domain::member::Role::Member,
            };
            let created = CreateMember::new(&env.deps)
                .execute(&env.alice.actor, input)
                .await
                .unwrap();
            tokens.push(created.token);
        }
        let open = OpenUiSession::new(&env.deps);
        let first = open.execute(tokens[0].expose(), None).await.unwrap();
        env.advance(Duration::hours(1));
        let browsers = Some(first.secret.expose());
        let again = open.execute(tokens[0].expose(), browsers).await.unwrap();
        assert_eq!(again.secret.expose(), first.secret.expose());
        let hash = env.deps.hasher.hash(&first.secret);
        let stored = env
            .deps
            .store
            .begin()
            .await
            .unwrap()
            .ui_session(&hash)
            .await;
        let end = stored.unwrap().unwrap().record.expires_at;
        assert_eq!(end, START + Duration::hours(1) + UI_SESSION_LIFETIME);
        let another = open.execute(tokens[1].expose(), browsers).await.unwrap();
        assert_ne!(another.secret.expose(), first.secret.expose());
        let mut tx = env.deps.store.read().await.unwrap();
        assert_eq!(
            tx.ui_session(&hash).await.unwrap(),
            None,
            "the browser no longer has the session it replaced"
        );
        drop(tx);
        let unknown = format!("yw_{}", "u".repeat(43));
        for ended in ["garbage", unknown.as_str()] {
            let opened = open.execute(tokens[0].expose(), Some(ended)).await.unwrap();
            assert_ne!(opened.secret.expose(), ended);
        }
    }

    #[tokio::test]
    async fn signing_in_sweeps_expired_sessions() {
        let env = Env::new().await;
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
        let open = OpenUiSession::new(&env.deps);
        let old = open.execute(created.token.expose(), None).await.unwrap();
        env.advance(UI_SESSION_LIFETIME + Duration::minutes(1));
        open.execute(created.token.expose(), None).await.unwrap();
        let mut tx = env.deps.store.begin().await.unwrap();
        let hash = env.deps.hasher.hash(&old.secret);
        assert_eq!(tx.ui_session(&hash).await.unwrap(), None);
    }
}
