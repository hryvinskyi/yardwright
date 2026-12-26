use yw_domain::event::PrMerged;

use super::*;
use crate::use_cases::review::{AfterPr, PrReport, ReportedEnd, StartReviewInput};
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

#[tokio::test]
async fn an_earlier_merge_counts_for_what_follows_only_when_the_log_says_it_delivered() {
    const TWO: &str = r#"{
        "stale_after": "24h",
        "repos": [
            {"id": "api", "remote": "github.com/acme/api",
             "protected_refs": [{"ref": "refs/heads/main", "pushers": ["alice"]}]},
            {"id": "web", "remote": "github.com/acme/web"}
        ]
    }"#;
    for (into, became) in [
        (Some("feature/refunds"), AfterPr::Working),
        (Some("main"), AfterPr::Completed),
        (None, AfterPr::Working),
    ] {
        let env = Env::with_settings(TWO).await;
        let item = env.item("gh:acme/api#1").await;
        let head = BranchName::parse("bob/refunds").unwrap();
        let named = |repo: &str| (repo.to_owned(), head.clone());
        let claimed = ClaimItem::new(&env.deps)
            .execute(
                &env.bob.actor,
                ClaimItemInput {
                    branches: ["api", "web"].map(named).into(),
                    item,
                    session: env.bob.session,
                    areas: Vec::new(),
                    wide: None,
                    kind: None,
                },
            )
            .await
            .unwrap();
        let merged = async |pr: &PrRef, base: &str| {
            let end = ReportedEnd::Merged {
                base: base.to_owned(),
                merged_at: OffsetDateTime::UNIX_EPOCH,
                files: None,
                head: None,
            };
            let report = PrReport {
                pr: pr.clone(),
                end,
            };
            ReportPr::new(&env.deps)
                .execute(&env.importer, report)
                .await
                .unwrap()
        };
        let (api, web) = ("acme/api#5", "acme/web#9");
        let (api, web) = (PrRef::parse(api).unwrap(), PrRef::parse(web).unwrap());
        let start = StartReview::new(&env.deps);
        if let Some(base) = into {
            let first = StartReviewInput {
                item,
                pr: api.clone(),
                more: true,
                head: None,
            };
            start.execute(&env.bob.actor, first).await.unwrap();
            assert_eq!(merged(&api, base).await[0].became, AfterPr::Working);
        } else {
            let logged = EventKind::PrMerged(PrMerged {
                item,
                member: env.bob.actor.member,
                pr: api,
                delivered: None,
            });
            let mut tx = env.deps.store.begin().await.unwrap();
            tx.append_event(env.project, env.now(), &logged)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let of_a_run = RecordRunReview {
            review: RunReview {
                item,
                claimed_at: claimed.outcome.claim().claimed_at,
                pr: web.clone(),
            },
            run: None,
            head: head.clone(),
        };
        start.execute_run(&env.bob.actor, of_a_run).await.unwrap();
        let left = merged(&web, "main").await;
        assert_eq!(left[0].became, became, "{into:?}");
    }
}
