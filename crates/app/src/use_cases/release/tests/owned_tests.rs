use super::*;
use crate::use_cases::testing::session;

#[tokio::test]
async fn conditional_release_refuses_another_session_of_the_same_member() {
    let env = Env::new().await;
    let who = &env.bob;
    let item = env.item("gh:acme/widgets#7").await;
    let started = ClaimItem::new(&env.deps)
        .execute(
            &who.actor,
            ClaimItemInput {
                item,
                session: who.session,
                areas: Vec::new(),
                branches: Default::default(),
                wide: None,
                kind: None,
            },
        )
        .await
        .unwrap();
    let other = session(&env.deps, &who.actor, "laptop", "laptop/other").await;
    ClaimItem::new(&env.deps)
        .execute(
            &who.actor,
            ClaimItemInput {
                item,
                session: other,
                areas: Vec::new(),
                branches: Default::default(),
                wide: None,
                kind: None,
            },
        )
        .await
        .unwrap();
    let claim = started.outcome.claim();
    let release = Release::new(&env.deps);
    for (session, claimed_at) in [
        (who.session, claim.claimed_at),
        (other, claim.claimed_at - Duration::SECOND),
    ] {
        let refused = release
            .execute_owned(&who.actor, item, session, claimed_at)
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "no_claim");
        assert_eq!(status(&env, item).await, ItemStatus::Claimed);
    }
    release
        .execute_owned(&who.actor, item, other, claim.claimed_at)
        .await
        .unwrap();
    assert_eq!(status(&env, item).await, ItemStatus::Open);
}
