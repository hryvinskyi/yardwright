use super::*;
use crate::use_cases::testing::session;

#[tokio::test]
async fn acquisition_recovery_requires_the_current_claim_to_have_started_in_the_session() {
    let env = Env::new().await;
    let who = &env.bob;
    let item = env.item("gh:acme/widgets#8").await;
    let run = session(&env.deps, &who.actor, "laptop", "laptop/run").await;
    let claims = ClaimItem::new(&env.deps);
    let input = |session| ClaimItemInput {
        item,
        session,
        areas: Vec::new(),
        branches: Default::default(),
        wide: None,
        kind: None,
    };
    claims
        .execute(&who.actor, input(who.session))
        .await
        .unwrap();
    claims.execute(&who.actor, input(run)).await.unwrap();

    let release = Release::new(&env.deps);
    let refused = release
        .execute_acquired(&who.actor, item, run)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "no_claim");
    assert_eq!(status(&env, item).await, ItemStatus::Claimed);

    release.execute(&who.actor, item).await.unwrap();
    claims.execute(&who.actor, input(run)).await.unwrap();
    // A stored claim can carry an instant read a moment after its event's.
    let mut work = Work::begin_for(&*env.deps.store, &who.actor).await.unwrap();
    let mut claim = work.claim(env.project, item).await.unwrap().unwrap();
    claim.claimed_at += Duration::microseconds(4);
    work.save_claim(env.project, &claim).await.unwrap();
    work.commit(&*env.deps.notifier).await.unwrap();
    release
        .execute_acquired(&who.actor, item, run)
        .await
        .unwrap();
    assert_eq!(status(&env, item).await, ItemStatus::Open);
}
