//! A claim passed to a run without a pool: what is stored and logged of it, and what the store tells
//! that keeps it from passing.

use time::Duration;

use yw_domain::claim::Claim;
use yw_domain::message::SessionLabel;
use yw_domain::review::PrRef;
use yw_domain::run::{RunItem, RunItems, RunReport, RunStanding, RunState};
use yw_domain::session::{AgentLabel, HostName};

use super::*;
use crate::use_cases::testing::Env;
use crate::use_cases::{
    ClaimItem, ClaimItemInput, RegisterSession, RegisterSessionInput, ReportedRuns, StartReview,
    StartReviewInput,
};

const FIRST: &str = "r-000000000001";
const SECOND: &str = "r-000000000002";

fn key(text: &str) -> RunKey {
    RunKey::parse(text).unwrap()
}

struct Scene {
    env: Env,
    item: ItemId,
    passing: ClaimPassing,
}

impl Scene {
    /// alice's claim on an item waits in review with pull request 12.
    async fn new() -> Self {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#42").await;
        let claim = ClaimItemInput {
            item,
            session: env.alice.session,
            areas: vec!["billing".to_owned()],
            wide: None,
            kind: None,
            branches: Default::default(),
        };
        let claims = ClaimItem::new(&env.deps);
        claims.execute(&env.alice.actor, claim).await.unwrap();
        let review = StartReviewInput {
            item,
            pr: PrRef::parse("acme/widgets#12").unwrap(),
            more: false,
            head: None,
        };
        let reviews = StartReview::new(&env.deps);
        reviews.execute(&env.alice.actor, review).await.unwrap();
        env.advance(Duration::HOUR);
        Self {
            passing: ClaimPassing::new(&env.deps),
            item,
            env,
        }
    }

    async fn claim(&self) -> Claim {
        let mut tx = self.env.deps.store.read().await.unwrap();
        tx.claim(self.env.project, self.item)
            .await
            .unwrap()
            .unwrap()
    }

    /// What the run `run` asks for the claim `seen` with, its session opened under `label`.
    async fn asks(&self, run: &str, label: &str, seen: &Claim) -> TakeOnInput {
        let session = RegisterSessionInput {
            host: HostName::parse("laptop").unwrap(),
            label: SessionLabel::parse(&format!("laptop/{label}")).unwrap(),
            agent: AgentLabel::parse("cli").unwrap(),
            push: false,
        };
        let sessions = RegisterSession::new(&self.env.deps);
        let opened = sessions.execute(&self.env.alice.actor, session).await;
        TakeOnInput {
            item: self.item,
            run: key(run),
            session: opened.unwrap().id,
            in_pool: false,
            seen: TakeOn {
                claimed_at: seen.claimed_at,
                renewed_at: seen.renewed_at,
                pull: PrRef::parse("acme/widgets#12").unwrap(),
            },
        }
    }

    async fn take_on(&self, input: TakeOnInput) -> Result<PassedClaim, AppError> {
        self.passing.take_on(&self.env.alice.actor, input).await
    }
}

#[tokio::test]
async fn of_two_runs_given_one_claim_the_first_renews_it_and_the_second_changes_nothing() {
    let scene = Scene::new().await;
    let given = scene.claim().await;
    let first = scene.asks(FIRST, FIRST, &given).await;
    let second = scene.asks(SECOND, SECOND, &given).await;
    let before = scene.env.events().await.len();

    let passed = scene.take_on(first.clone()).await.unwrap();
    let stored = scene.claim().await;
    assert_eq!(stored, passed.claim.claim);
    let expected = Claim {
        session: first.session,
        renewed_at: scene.env.now(),
        last_seen: scene.env.now(),
        ..given.clone()
    };
    assert_eq!(stored, expected);
    scene.env.advance(Duration::SECOND);
    scene.take_on(first.clone()).await.unwrap();
    let refused = scene.take_on(second).await.unwrap_err();
    assert_eq!(refused.code(), "run_claim_changed");

    assert_eq!(scene.claim().await, stored);
    let renewed = EventKind::Renewed(Renewed {
        item: scene.item,
        member: scene.env.alice.actor.member,
        session: first.session,
        host: given.host.clone(),
        areas: given.areas.iter().cloned().collect(),
    });
    assert_eq!(scene.env.kinds_after(before).await, [renewed]);
}

#[tokio::test]
async fn a_claim_passes_to_no_run_while_another_is_reported_at_work_or_its_session_is_not_its_own()
{
    let scene = Scene::new().await;
    let given = scene.claim().await;
    let report = RunReport {
        seq: 1,
        standing: RunStanding {
            state: RunState::Implementing,
            held_up: false,
            round: 1,
            checks: None,
        },
        reason: None,
        items: RunItems::new(vec![RunItem {
            item: scene.item,
            claimed_at: None,
        }])
        .unwrap(),
        machine: None,
        spending: None,
        story: None,
        pipeline: None,
        sessions: None,
        began: None,
        drift: None,
    };
    let alice = &scene.env.alice.actor;
    let reports = ReportedRuns::new(&scene.env.deps);
    reports.report(alice, key(SECOND), report).await.unwrap();
    for (input, code) in [
        (scene.asks(FIRST, FIRST, &given).await, "run_at_work"),
        (
            scene.asks(FIRST, SECOND, &given).await,
            "run_session_mismatch",
        ),
    ] {
        let refused = scene.take_on(input).await.unwrap_err();
        assert_eq!(refused.code(), code);
        assert_eq!(scene.claim().await, given);
    }
}
