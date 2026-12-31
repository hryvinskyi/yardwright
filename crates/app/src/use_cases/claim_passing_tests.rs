//! A claim passed to a run and back: what is stored and logged of it, what the store tells that keeps
//! it from passing, and the overlaps that come and go with its owner.

use time::Duration;

use yw_domain::claim::Claim;
use yw_domain::commit::CommitSha;
use yw_domain::message::SessionLabel;
use yw_domain::paths::RelPath;
use yw_domain::radar::{BranchName, FootprintBase, Overlap};
use yw_domain::report::MachineId;
use yw_domain::review::PrRef;
use yw_domain::run::story::{PublishedStory, Story};
use yw_domain::run::{RunItem, RunItems, RunReport, RunStanding, RunState};
use yw_domain::session::{AgentLabel, HostName};
use yw_domain::slot::Purpose;
use yw_domain::worktree::{HoldItem, PoolId, WorktreeName};

use super::*;
use crate::use_cases::testing::Env;
use crate::use_cases::{
    ClaimItem, ClaimItemInput, FootprintInput, FootprintRecorded, RecordFootprint, RegisterSession,
    RegisterSessionInput, ReportedRuns, StartReview, StartReviewInput, TakeWorktree,
    TakeWorktreeInput,
};

const FIRST: &str = "r-000000000001";
const SECOND: &str = "r-000000000002";

fn key(text: &str) -> RunKey {
    RunKey::parse(text).unwrap()
}

/// alice claims the item, her work on it on `branch`.
async fn claimed(env: &Env, item: ItemId, areas: &[&str], branch: &str) {
    let branch = BranchName::parse(branch).unwrap();
    let claim = ClaimItemInput {
        item,
        session: env.alice.session,
        areas: areas.iter().map(|area| (*area).to_owned()).collect(),
        wide: None,
        kind: None,
        branches: [("default".to_owned(), branch)].into(),
    };
    let claims = ClaimItem::new(&env.deps);
    claims.execute(&env.alice.actor, claim).await.unwrap();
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
        claimed(&env, item, &["billing"], "alice/42-round").await;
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

    /// The session takes a tree of a pool for the item.
    async fn takes_a_tree(&self, session: SessionId) {
        let taken = TakeWorktreeInput {
            session,
            machine: MachineId::parse(&"0123456789abcdef".repeat(2)).unwrap(),
            pool: PoolId::parse("a1b2c3").unwrap(),
            names: vec![WorktreeName::parse("worktree1").unwrap()],
            agent: None,
            purpose: Purpose::parse("rounding").unwrap(),
            item: HoldItem::Named(self.item),
        };
        let trees = TakeWorktree::new(&self.env.deps);
        trees.execute(&self.env.alice.actor, taken).await.unwrap();
    }

    /// `branch`, on which the work of the claim on `item` is, changes the file `round.rs`.
    async fn changes_the_file(&self, item: ItemId, branch: &str) {
        let footprint = FootprintInput {
            item,
            repo: "default".to_owned(),
            branch: BranchName::parse(branch).unwrap(),
            base: FootprintBase {
                branch: BranchName::parse("main").unwrap(),
                sha: CommitSha::parse("abcd").unwrap(),
                at: self.env.now(),
            },
            paths: [RelPath::parse("round.rs").unwrap()].into(),
            truncated: false,
        };
        let footprints = RecordFootprint::new(&self.env.deps);
        let recorded = footprints.execute(&self.env.importer, footprint).await;
        assert_eq!(
            recorded.unwrap(),
            FootprintRecorded::Stored { changed: true }
        );
    }

    async fn overlaps(&self) -> Vec<Overlap> {
        let mut tx = self.env.deps.store.read().await.unwrap();
        tx.overlaps(self.env.project).await.unwrap()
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
async fn a_claim_passes_to_no_run_whose_session_is_not_its_own_or_while_another_is_in_the_way() {
    let scene = Scene::new().await;
    let given = scene.claim().await;
    let story = Story::new("Round the bill", "Cents get lost.", &[], &[]).unwrap();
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
    let waits = RunReport {
        seq: 2,
        standing: RunStanding {
            state: RunState::WaitingForPerson,
            ..report.standing
        },
        story: Some(PublishedStory {
            story,
            pull: PrRef::parse("acme/widgets#12").unwrap(),
            shared: false,
        }),
        ..report.clone()
    };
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

    reports.report(alice, key(SECOND), waits).await.unwrap();
    let input = scene.asks(FIRST, FIRST, &given).await;
    let refused = scene.take_on(input).await.unwrap_err();
    assert_eq!(refused.code(), "run_waits_there");
    assert!(refused.to_string().contains(SECOND), "{refused}");
}

#[tokio::test]
async fn work_of_a_member_on_one_file_overlaps_while_a_run_owns_one_of_their_claims() {
    let scene = Scene::new().await;
    let beside = scene.env.item("gh:acme/widgets#43").await;
    claimed(&scene.env, beside, &[], "alice/43-totals").await;
    scene.changes_the_file(scene.item, "alice/42-round").await;
    scene.changes_the_file(beside, "alice/43-totals").await;
    assert_eq!(scene.overlaps().await, []);

    let given = scene.claim().await;
    let input = TakeOnInput {
        in_pool: true,
        ..scene.asks(FIRST, FIRST, &given).await
    };
    scene.takes_a_tree(input.session).await;
    let taken = scene.take_on(input).await.unwrap();
    let overlaps = scene.overlaps().await;
    let of: Vec<_> = overlaps.iter().map(Overlap::items).collect();
    assert_eq!(of, [&[scene.item, beside].into()]);

    let back = PassBackInput {
        item: scene.item,
        run: key(FIRST),
        claimed_at: taken.claim.claim.claimed_at,
    };
    let alice = &scene.env.alice.actor;
    scene.passing.pass_back(alice, back).await.unwrap();
    assert_eq!(scene.overlaps().await, []);
}
