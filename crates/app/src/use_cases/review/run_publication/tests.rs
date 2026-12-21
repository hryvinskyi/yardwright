use super::*;
use crate::use_cases::testing::Env;
use crate::use_cases::{ClaimItem, ClaimItemInput};

#[tokio::test]
async fn a_run_hands_over_its_pull_request_when_time_passed_while_it_claimed() {
    let env = Env::new().await;
    let item = env.item("gh:acme/widgets#1").await;
    env.fakes.clock.run_by(time::Duration::nanoseconds(1));
    let claimed = ClaimItem::new(&env.deps)
        .execute(
            &env.bob.actor,
            ClaimItemInput {
                branches: Default::default(),
                item,
                session: env.bob.session,
                areas: Vec::new(),
                wide: None,
                kind: None,
            },
        )
        .await
        .unwrap();
    let pr = PrRef::parse("acme/widgets#7").unwrap();
    StartReview::new(&env.deps)
        .execute_run(
            &env.bob.actor,
            RecordRunReview {
                review: RunReview {
                    item,
                    claimed_at: claimed.outcome.claim().claimed_at,
                    pr: pr.clone(),
                },
                run: None,
                head: BranchName::parse_ref("bob/refunds").unwrap(),
            },
        )
        .await
        .unwrap();
    let mut work = Work::begin_reading_for(&*env.deps.store, &env.bob.actor)
        .await
        .unwrap();
    let claim = work.claim(env.project, item).await.unwrap().unwrap();
    assert!(claim.state.records(&pr), "{claim:?}");
}

#[tokio::test]
async fn a_run_settles_a_claim_stored_a_hair_after_its_event_and_never_a_later_one() {
    let env = Env::new().await;
    let item = env.item("gh:acme/widgets#1").await;
    ClaimItem::new(&env.deps)
        .execute(
            &env.bob.actor,
            ClaimItemInput {
                branches: Default::default(),
                item,
                session: env.bob.session,
                areas: Vec::new(),
                wide: None,
                kind: None,
            },
        )
        .await
        .unwrap();
    let pr = PrRef::parse("acme/widgets#7").unwrap();
    let hand_over = async |after: time::Duration| {
        let mut work = Work::begin_for(&*env.deps.store, &env.bob.actor)
            .await
            .unwrap();
        let mut claim = work.claim(env.project, item).await.unwrap().unwrap();
        claim.claimed_at = env.now() + after;
        work.save_claim(env.project, &claim).await.unwrap();
        work.commit(&*env.deps.notifier).await.unwrap();
        let review = RunReview {
            item,
            claimed_at: claim.claimed_at,
            pr: pr.clone(),
        };
        let handed = StartReview::new(&env.deps)
            .execute_run(
                &env.bob.actor,
                RecordRunReview {
                    review: review.clone(),
                    run: None,
                    head: BranchName::parse_ref("bob/refunds").unwrap(),
                },
            )
            .await;
        (review, handed)
    };
    let (_, later) = hand_over(time::Duration::seconds(1)).await;
    assert_eq!(
        later.as_ref().err().map(AppError::code),
        Some("run_review_changed"),
        "{later:?}"
    );
    let (review, handed) = hand_over(time::Duration::microseconds(4)).await;
    handed.unwrap();
    let settled = ReportPr::new(&env.deps)
        .execute_run(
            &env.bob.actor,
            SettleRunReview {
                review,
                end: VerifiedEnd::Closed,
            },
        )
        .await
        .unwrap();
    assert!(!settled);
    let mut work = Work::begin_reading_for(&*env.deps.store, &env.bob.actor)
        .await
        .unwrap();
    let claim = work.claim(env.project, item).await.unwrap().unwrap();
    assert!(!claim.state.records(&pr), "{claim:?}");
}

#[tokio::test]
async fn a_draft_settlement_cannot_deliver_a_merge_the_project_has_not_observed() {
    let env = Env::new().await;
    let item = env.item("gh:acme/widgets#1").await;
    ClaimItem::new(&env.deps)
        .execute(
            &env.bob.actor,
            ClaimItemInput {
                branches: Default::default(),
                item,
                session: env.bob.session,
                areas: Vec::new(),
                wide: None,
                kind: None,
            },
        )
        .await
        .unwrap();
    let review = RunReview {
        item,
        claimed_at: env.now(),
        pr: PrRef::parse("acme/widgets#7").unwrap(),
    };
    StartReview::new(&env.deps)
        .execute_run(
            &env.bob.actor,
            RecordRunReview {
                review: review.clone(),
                run: None,
                head: BranchName::parse_ref("bob/refunds").unwrap(),
            },
        )
        .await
        .unwrap();
    let result = ReportPr::new(&env.deps)
        .execute_run(
            &env.bob.actor,
            SettleRunReview {
                review,
                end: VerifiedEnd::Merged {
                    base: BranchName::parse_ref("main").unwrap(),
                    merged_at: None,
                    evidence: Evidence::parse("Checked the refund calculation.").unwrap(),
                },
            },
        )
        .await;
    assert_eq!(
        result.as_ref().err().map(AppError::code),
        Some("run_merge_pending"),
        "{result:?}"
    );
}
