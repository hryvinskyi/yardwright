//! Turning a bearer token into the member it authenticates.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::integration::{CallKind, call_due, signals_integration};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, Store, StoreResult, TokenHasher, Tx};
use crate::records::MemberRecord;
use crate::token::{SecretToken, TokenHash};
use crate::work::Work;

/// Finds the member a token authenticates. A malformed, unknown or revoked token, a token whose
/// member is gone or was removed from the project, and one of a project whose time ran out, are all
/// refused the same way. The calls that are an integration's sign of life — every call of an
/// integration's token, and an admin's calls that only an integration's job makes — are recorded,
/// at most one a minute, so the project can tell when its integrations fall silent without a write
/// on every request of a worker that polls. A project that takes no changes records none, and its
/// tokens authenticate until its time runs out.
pub struct Authenticate {
    store: Arc<dyn Store>,
    hasher: Arc<dyn TokenHasher>,
    clock: Arc<dyn Clock>,
}

impl Authenticate {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            hasher: deps.hasher.clone(),
            clock: deps.clock.clone(),
        }
    }

    /// Authenticates the token's text.
    ///
    /// # Errors
    /// [`AppError::Unauthorized`] for every way the token can fail; [`AppError::Store`] when the
    /// store fails.
    pub async fn execute(&self, token: &str) -> Result<Actor, AppError> {
        self.execute_for(token, CallKind::Ordinary).await
    }

    /// Authenticates the token's text for a call of this kind.
    ///
    /// # Errors
    /// [`AppError::Unauthorized`] for every way the token can fail; [`AppError::Store`] when the
    /// store fails.
    pub async fn execute_for(&self, token: &str, call: CallKind) -> Result<Actor, AppError> {
        let now = self.clock.now();
        let mut tx = self.store.begin().await?;
        let actor = authenticate_in(&mut *tx, &*self.hasher, token, now).await?;
        if signals_integration(actor.role, call) {
            let last = tx.last_call(actor.project, actor.member).await?;
            if call_due(last, now) {
                let mut work = Work::adopt(tx, actor.project);
                work.record_call(actor.project, actor.member, now).await?;
                work.commit_reading_quietly().await?;
            }
        }
        Ok(actor)
    }
}

/// Whether the token of this hash is still a token of `member` in their project.
pub(crate) async fn is_in_use(
    work: &mut Work,
    member: MemberId,
    token: &TokenHash,
) -> Result<bool, AppError> {
    let found = work.token_by_hash(token).await?;
    Ok(found.is_some_and(|found| {
        found.project == work.project_id()
            && found.record.member == member
            && found.record.is_active()
    }))
}

/// Refuses an actor whose token no longer authenticates them in a project that is there at `now`.
pub(crate) async fn still_signed_in(
    work: &mut Work,
    actor: &Actor,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    if is_in_use(work, actor.member, &actor.token).await?
        && is_there(&mut **work, actor.project, now).await?
    {
        Ok(())
    } else {
        Err(AppError::Unauthorized)
    }
}

/// Whether whoever comes to the project at `now` finds it: once the time of one that is to be deleted
/// ran out, it is as if it had never been, though its rows may go later.
pub(crate) async fn is_there(
    tx: &mut dyn Tx,
    project: ProjectId,
    now: OffsetDateTime,
) -> StoreResult<bool> {
    let project = tx.project(project).await?;
    Ok(project.is_some_and(|project| project.ends.is_none_or(|ends| !ends.is_over(now))))
}

/// Authenticates a token inside an open transaction.
pub(crate) async fn authenticate_in(
    tx: &mut dyn Tx,
    hasher: &dyn TokenHasher,
    token: &str,
    now: OffsetDateTime,
) -> Result<Actor, AppError> {
    let token = SecretToken::parse(token).map_err(|_| AppError::Unauthorized)?;
    authenticate_hash_in(tx, hasher.hash(&token), now).await
}

/// Authenticates the token of this hash inside an open transaction.
pub(crate) async fn authenticate_hash_in(
    tx: &mut dyn Tx,
    hash: TokenHash,
    now: OffsetDateTime,
) -> Result<Actor, AppError> {
    let found = tx
        .token_by_hash(&hash)
        .await?
        .filter(|found| found.record.is_active())
        .ok_or(AppError::Unauthorized)?;
    let member = tx
        .member(found.project, found.record.member)
        .await?
        .filter(MemberRecord::is_present)
        .ok_or(AppError::Unauthorized)?;
    if !is_there(tx, found.project, now).await? {
        return Err(AppError::Unauthorized);
    }
    Ok(Actor {
        project: found.project,
        member: member.id,
        role: member.role,
        token: hash,
    })
}

#[cfg(test)]
mod tests {
    use yw_domain::member::Role;

    use super::*;
    use crate::token::TokenPrefix;
    use crate::use_cases::testing::Env;
    use crate::use_cases::{CreateMember, CreateMemberInput, RevokeToken};

    #[tokio::test]
    async fn a_token_authenticates_its_member_in_its_project() {
        let env = Env::new().await;
        assert_eq!(env.bob.actor.project, env.project);
        assert_eq!(env.bob.actor.role, Role::Member);
        assert_ne!(env.alice.actor.member, env.bob.actor.member);
    }

    #[tokio::test]
    async fn an_admins_call_is_recorded_only_when_it_is_one_an_integrations_job_makes() {
        let env = Env::new().await;
        let calls = || async {
            let mut tx = env.deps.store.begin().await.unwrap();
            tx.last_calls(env.project).await.unwrap()
        };
        let token = CreateMember::new(&env.deps)
            .execute(
                &env.alice.actor,
                CreateMemberInput {
                    member: crate::use_cases::testing::new_member("carol"),
                    role: Role::Admin,
                },
            )
            .await
            .unwrap()
            .token;
        let authenticate = Authenticate::new(&env.deps);
        let carol = authenticate.execute(token.expose()).await.unwrap();
        let made = |calls: Vec<(_, _)>| calls.iter().any(|(member, _)| *member == carol.member);
        assert!(!made(calls().await), "an ordinary call is not recorded");
        authenticate
            .execute_for(token.expose(), CallKind::Integration)
            .await
            .unwrap();
        assert!(made(calls().await), "the job's call is recorded");
    }

    #[tokio::test]
    async fn an_integrations_call_is_recorded_and_a_persons_is_not() {
        let env = Env::new().await;
        let calls = || async {
            let mut tx = env.deps.store.begin().await.unwrap();
            tx.last_calls(env.project).await.unwrap()
        };
        let before = calls().await;
        assert_eq!(
            before.iter().map(|(member, _)| *member).collect::<Vec<_>>(),
            [env.importer.member],
            "only the integration's own sign-in was recorded"
        );
        let token = CreateMember::new(&env.deps)
            .execute(
                &env.alice.actor,
                CreateMemberInput {
                    member: crate::use_cases::testing::new_member("worker"),
                    role: Role::Importer,
                },
            )
            .await
            .unwrap()
            .token;
        env.fakes.clock.advance(time::Duration::minutes(3));
        let authenticate = Authenticate::new(&env.deps);
        let worker = authenticate.execute(token.expose()).await.unwrap();
        let first = crate::use_cases::testing::START + time::Duration::minutes(3);
        let after = calls().await;
        assert_eq!(after.len(), 2);
        assert!(after.contains(&(worker.member, first)));
        env.fakes.clock.advance(time::Duration::seconds(30));
        authenticate.execute(token.expose()).await.unwrap();
        assert!(
            calls().await.contains(&(worker.member, first)),
            "a call within the minute is not written again"
        );
        env.fakes.clock.advance(time::Duration::seconds(31));
        authenticate.execute(token.expose()).await.unwrap();
        assert!(
            calls()
                .await
                .contains(&(worker.member, first + time::Duration::seconds(61)))
        );
    }

    #[tokio::test]
    async fn every_bad_token_is_refused_alike() {
        let env = Env::new().await;
        let authenticate = Authenticate::new(&env.deps);
        let unknown = format!("yw_{}", "q".repeat(43));
        for text in ["", "not a token", "yw_short", unknown.as_str()] {
            let error = authenticate.execute(text).await.unwrap_err();
            assert!(matches!(error, AppError::Unauthorized), "{text:?}");
        }
    }

    #[tokio::test]
    async fn a_revoked_token_no_longer_authenticates() {
        let env = Env::new().await;
        let created = CreateMember::new(&env.deps)
            .execute(
                &env.alice.actor,
                CreateMemberInput {
                    member: crate::use_cases::testing::new_member("carol"),
                    role: Role::Member,
                },
            )
            .await
            .unwrap();
        let authenticate = Authenticate::new(&env.deps);
        assert!(authenticate.execute(created.token.expose()).await.is_ok());
        let prefix = TokenPrefix::parse(created.token.prefix().as_str()).unwrap();
        RevokeToken::new(&env.deps)
            .execute(&env.alice.actor, prefix)
            .await
            .unwrap();
        let error = authenticate
            .execute(created.token.expose())
            .await
            .unwrap_err();
        assert!(matches!(error, AppError::Unauthorized));
    }
}
