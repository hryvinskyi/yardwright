//! The members' tokens over the in-memory store: as the passes read them, and as their owners
//! store and clear them.

use super::*;
use crate::fakes::{FakeSealer, ScriptedVerifier};
use crate::ports::{SealError, SealedToken, TokenSealer, TokenTools, TrackerCredentials};
use crate::use_cases::testing::Env;

/// A cipher under whose key no stored token opens.
struct OpensNothing;

impl TokenSealer for OpensNothing {
    fn key(&self) -> KeyId {
        KeyId::from_bytes([2; 8])
    }

    fn seal(&self, _: &TrackerToken, _: TokenOwner) -> Result<SealedToken, SealError> {
        Err(SealError("this cipher seals nothing".into()))
    }

    fn open(&self, _: &SealedToken, _: TokenOwner) -> Option<TrackerToken> {
        None
    }
}

#[tokio::test]
async fn a_token_that_does_not_open_is_no_usable_one_and_stays_unmarked_where_the_project_moved() {
    let env = Env::new().await;
    let bob = env.bob.actor.member;
    let stored = StoredTrackerToken {
        member: bob,
        sealed: SealedToken {
            key: KeyId::from_bytes([1; 8]),
            nonce: vec![1; 24],
            ciphertext: vec![7; 40],
        },
        login: ExternalLogin::parse("bob-gh").unwrap(),
        scopes: None,
        set_at: env.now(),
        last_used_at: None,
        refused: None,
    };
    let mut tx = env.deps.store.begin().await.unwrap();
    tx.put_tracker_token(env.project, &stored).await.unwrap();
    tx.commit().await.unwrap();
    env.move_away(None).await;
    let events = env.events().await;
    let credentials = StoredCredentials::new(&Dependencies {
        tracker_tokens: TrackerTokens::On(TokenTools {
            sealer: Arc::new(OpensNothing),
            verifier: Arc::new(ScriptedVerifier::default()),
        }),
        ..env.deps.clone()
    });

    let usable = credentials.usable_token(env.project, bob).await.unwrap();

    assert!(usable.is_none());
    let mut tx = env.deps.store.read().await.unwrap();
    assert_eq!(
        tx.tracker_token(env.project, bob).await.unwrap(),
        Some(stored)
    );
    assert_eq!(env.events().await, events, "bob is told nothing");
}

/// The project's dependencies on a server that keeps tokens, where bob, known as `bob-gh`, stored
/// the one GitHub knows him by.
async fn with_bobs_token(env: &Env) -> Dependencies {
    let verifier = Arc::new(ScriptedVerifier::default());
    verifier.accepts("bobs-token", "bob-gh", None);
    let deps = Dependencies {
        tracker_tokens: TrackerTokens::On(TokenTools {
            sealer: Arc::new(FakeSealer::new(KeyId::from_bytes([1; 8]))),
            verifier,
        }),
        ..env.deps.clone()
    };
    set_bobs_token(env, &deps).await.unwrap();
    deps
}

async fn set_bobs_token(env: &Env, deps: &Dependencies) -> Result<TokenStatus, AppError> {
    SetTrackerToken::new(deps)
        .execute(&env.bob.actor, TrackerToken::parse("bobs-token").unwrap())
        .await
}

async fn bobs_token(env: &Env) -> Option<StoredTrackerToken> {
    let mut tx = env.deps.store.read().await.unwrap();
    tx.tracker_token(env.project, env.bob.actor.member)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_member_takes_their_token_back_from_where_the_project_moved_and_stores_none_there_again()
{
    let env = Env::new().await;
    let deps = with_bobs_token(&env).await;
    env.move_away(None).await;

    let removed = ClearTrackerToken::new(&deps)
        .execute(&env.bob.actor)
        .await
        .unwrap();

    assert!(removed);
    assert_eq!(bobs_token(&env).await, None);
    let refused = set_bobs_token(&env, &deps).await.unwrap_err();
    assert_eq!(refused.code(), "project_moved");
    assert_eq!(bobs_token(&env).await, None);
}

#[tokio::test]
async fn a_use_of_a_token_is_not_recorded_where_the_project_moved() {
    let env = Env::new().await;
    let deps = with_bobs_token(&env).await;
    let stored = bobs_token(&env).await;
    assert!(stored.is_some());
    env.move_away(None).await;

    StoredCredentials::new(&deps)
        .mark_used(env.project, env.bob.actor.member, env.now())
        .await
        .unwrap();

    assert_eq!(bobs_token(&env).await, stored);
}
