use super::*;
use crate::use_cases::testing::Env;
use crate::use_cases::{ClaimItem, ClaimItemInput};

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
