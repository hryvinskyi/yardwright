//! The passes the service runs on its own, over a project that takes no changes: one that moves to
//! another server or is to be deleted after a pass listed it and before its turn comes, and one that
//! was to be deleted before.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use time::Duration;

use yw_domain::handle::Handle;
use yw_domain::handover::ClaimKind;
use yw_domain::ids::ProjectId;
use yw_domain::message::{Body, Importance, SessionLabel, Subject};
use yw_domain::notify::{ChannelAddress, ChannelKind};
use yw_domain::project::{Ends, ProjectSlug};
use yw_domain::report::MachineId;
use yw_domain::slot::{Purpose, SlotName};
use yw_domain::worktree::{HoldItem, PoolId, WorktreeName};

use super::testing::{Env, Person, START, move_away, new_member, set_ends};
use super::*;
use crate::AppError;
use crate::fakes::RecordingSender;
use crate::ports::{ChannelRegistry, ChannelSender, Store, StoreResult, Tx};
use crate::public_url::PublicUrl;
use crate::records::{ChannelRecord, ChannelState};

const SETTINGS: &str = r#"{
    "areas": [{"name": "billing", "paths": ["packages/billing/**"]}],
    "slots": [{"name": "deploy:prod", "max_hold": "30m"}]
}"#;

/// Why the project takes no changes.
#[derive(Debug, Clone, Copy)]
enum ClosedBy {
    AMove,
    ItsEnd,
}

/// A store that closes `project` just before its second transaction opens: a pass lists its projects
/// in the first.
struct ClosesOnceListed {
    store: Arc<dyn Store>,
    project: ProjectId,
    by: ClosedBy,
    opened: AtomicUsize,
}

impl ClosesOnceListed {
    async fn opening(&self) {
        if self.opened.fetch_add(1, Ordering::SeqCst) == 1 {
            match self.by {
                ClosedBy::AMove => move_away(&*self.store, self.project, None).await,
                ClosedBy::ItsEnd => {
                    let ends = Ends::begun(START, None);
                    set_ends(&*self.store, self.project, Some(ends)).await;
                }
            }
        }
    }
}

#[async_trait]
impl Store for ClosesOnceListed {
    async fn begin(&self) -> StoreResult<Box<dyn Tx>> {
        self.opening().await;
        self.store.begin().await
    }

    async fn read(&self) -> StoreResult<Box<dyn Tx>> {
        self.opening().await;
        self.store.read().await
    }
}

/// The passes that report the projects they failed in.
#[derive(Debug, Clone, Copy)]
enum Pass {
    Slots,
    Worktrees,
    Handovers,
    Claims,
    Grants,
    Overlaps,
    Notifications,
    Sends,
    Retention,
    TrackerWorker,
    TrackerIngest,
    TrackerForge,
}

impl Pass {
    const ALL: [Self; 12] = [
        Self::Slots,
        Self::Worktrees,
        Self::Handovers,
        Self::Claims,
        Self::Grants,
        Self::Overlaps,
        Self::Notifications,
        Self::Sends,
        Self::Retention,
        Self::TrackerWorker,
        Self::TrackerIngest,
        Self::TrackerForge,
    ];

    /// Runs the pass once; the failures it reports.
    async fn failures(self, app: &UseCases) -> Vec<(ProjectId, AppError)> {
        match self {
            Self::Slots => app.tick_slots.execute().await.unwrap().failed,
            Self::Worktrees => {
                let report = app.tick_worktrees.execute().await.unwrap();
                let failed = report.failed.into_iter();
                failed.map(|(project, _, error)| (project, error)).collect()
            }
            Self::Handovers => app.tick_handovers.execute().await.unwrap().failed,
            Self::Claims => app.tick_claims.execute().await.unwrap().failed,
            Self::Grants => app.tick_grants.execute().await.unwrap().failed,
            Self::Overlaps => app.tick_overlaps.execute().await.unwrap().failed,
            Self::Notifications => app.tick_notifications.execute().await.unwrap().failed,
            Self::Sends => app.send_notifications.execute().await.unwrap().failed,
            Self::Retention => app.prune.execute().await.unwrap().failed,
            Self::TrackerWorker => app.tracker_worker.execute().await.unwrap().failed,
            Self::TrackerIngest => app.tracker_ingest.execute().await.unwrap().failed,
            Self::TrackerForge => app.tracker_forge.execute().await.unwrap().failed,
        }
    }
}

/// `who` claims a new item with billing, as work of this kind.
async fn claims_billing(env: &Env, who: &Person, reference: &str, kind: ClaimKind) {
    let item = env.item(reference).await;
    ClaimItem::new(&env.deps)
        .execute(
            &who.actor,
            ClaimItemInput {
                branches: Default::default(),
                wide: None,
                item,
                session: who.session,
                areas: vec!["billing".to_owned()],
                kind: Some(kind),
            },
        )
        .await
        .unwrap();
}

/// A project with work for every pass: alice holds a slot, a worktree and, as debt work, the area
/// bob's claim waits for; and bob's urgent message to her is due on her Slack channel.
async fn busy() -> (Env, Dependencies) {
    let env = Env::with_settings(SETTINGS).await;
    let deps = Dependencies {
        channels: Arc::new(ChannelRegistry::new([
            Arc::new(RecordingSender::new(ChannelKind::Slack)) as Arc<dyn ChannelSender>,
        ])),
        public_url: Some(PublicUrl::parse("https://yw.example.com").unwrap()),
        ..env.deps.clone()
    };
    let alice = &env.alice;
    TakeSlot::new(&deps)
        .execute(
            &alice.actor,
            TakeSlotInput {
                slot: SlotName::parse("deploy:prod").unwrap(),
                session: alice.session,
                purpose: Purpose::parse("ship 2.4").unwrap(),
                item: None,
                mode: HoldMode::Session,
            },
        )
        .await
        .unwrap();
    TakeWorktree::new(&deps)
        .execute(
            &alice.actor,
            TakeWorktreeInput {
                session: alice.session,
                machine: MachineId::from_bits(1),
                pool: PoolId::parse("a1").unwrap(),
                names: vec![WorktreeName::parse("worktree1").unwrap()],
                agent: None,
                purpose: Purpose::parse("fix the invoice totals").unwrap(),
                item: HoldItem::Unknown,
            },
        )
        .await
        .unwrap();
    claims_billing(&env, alice, "gh:acme/widgets#7", ClaimKind::Debt).await;
    claims_billing(&env, &env.bob, "gh:acme/widgets#42", ClaimKind::Feature).await;
    let channel = ChannelRecord {
        member: alice.actor.member,
        kind: ChannelKind::Slack,
        state: ChannelState::Confirmed {
            address: ChannelAddress::parse(ChannelKind::Slack, "U0ALICE01").unwrap(),
            at: env.now(),
        },
        created_at: env.now(),
    };
    let mut tx = deps.store.begin().await.unwrap();
    tx.put_channel(env.project, &channel).await.unwrap();
    tx.commit().await.unwrap();
    StartThread::new(&deps)
        .execute(
            &env.bob.actor,
            StartThreadInput {
                subject: Subject::parse("Deploy now").unwrap(),
                to: Addressees::Members(vec![Handle::parse("alice").unwrap()]),
                item: None,
                label: SessionLabel::parse("desktop/77aa01bc").unwrap(),
                body: Body::parse("The release waits for you.").unwrap(),
                importance: Importance::Urgent,
                ack_required: true,
            },
        )
        .await
        .unwrap();
    env.advance(Duration::minutes(10));
    let made = TickNotifications::new(&deps).execute().await.unwrap();
    assert!(made.created > 0, "a notification is due: {made:?}");
    (env, deps)
}

/// The use cases over a store in which the project is closed once a pass listed it.
async fn over_a_closing_project(env: &Env, deps: &Dependencies, by: ClosedBy) -> UseCases {
    let mut tx = deps.store.begin().await.unwrap();
    tx.set_project_moved(env.project, None).await.unwrap();
    tx.set_project_ends(env.project, None).await.unwrap();
    tx.commit().await.unwrap();
    UseCases::new(&Dependencies {
        store: Arc::new(ClosesOnceListed {
            store: deps.store.clone(),
            project: env.project,
            by,
            opened: AtomicUsize::new(0),
        }),
        ..deps.clone()
    })
}

/// The project's log, and what it has that a pass ends, releases or sends when its time is over.
async fn kept(env: &Env, deps: &Dependencies) -> String {
    let mut tx = deps.store.read().await.unwrap();
    let claims = tx.claims(env.project).await.unwrap();
    let slots = tx.slot_board(env.project).await.unwrap();
    let worktrees = tx.worktree_pools(env.project).await.unwrap();
    let notifications = tx.pending_notifications(env.project).await.unwrap();
    assert!(!claims.is_empty() && !worktrees.is_empty() && !notifications.is_empty());
    let events = env.events().await;
    format!("{events:?}\n{claims:?}\n{slots:?}\n{worktrees:?}\n{notifications:?}")
}

#[tokio::test]
async fn a_project_closed_once_a_pass_listed_it_is_no_failure_of_the_pass_and_stays_as_it_is() {
    for by in [ClosedBy::AMove, ClosedBy::ItsEnd] {
        let (env, deps) = busy().await;
        env.advance(Duration::days(3));
        let before = kept(&env, &deps).await;
        let mut failures = Vec::new();
        for pass in Pass::ALL {
            let app = over_a_closing_project(&env, &deps, by).await;
            failures.extend(
                pass.failures(&app)
                    .await
                    .into_iter()
                    .map(|(_, error)| format!("{pass:?}: {error:?}")),
            );
            let project = env.stored().await;
            assert!(project.closed().is_some(), "{pass:?} reached the project");
            assert_eq!(kept(&env, &deps).await, before, "{by:?}, {pass:?}");
        }
        assert!(failures.is_empty(), "{by:?}: {failures:#?}");
    }
}

#[tokio::test]
async fn the_project_after_one_closed_mid_pass_is_still_swept() {
    let (env, deps) = busy().await;
    InitProject::new(&deps)
        .execute(InitProjectInput {
            slug: ProjectSlug::parse("gadgets").unwrap(),
            admin: new_member("dave"),
        })
        .await
        .unwrap();
    let swept = over_a_closing_project(&env, &deps, ClosedBy::AMove)
        .await
        .tick_claims
        .execute()
        .await
        .unwrap();
    assert_eq!(swept.projects, 1, "gadgets alone: {swept:?}");
}
