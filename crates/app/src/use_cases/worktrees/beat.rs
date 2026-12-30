//! The holders' signs of life, which keep their holds from going silent, and the branches the
//! worktrees they work in are on.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::radar::{BranchName, WorktreeRef};
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_domain::repo::RepoId;
use yw_domain::report::MachineId;
use yw_domain::worktree::{
    AgentKey, Beaten, PoolId, PoolKey, WorktreeBeat, WorktreeName, WorktreePool, decide_beat,
};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, IdGen, Store};
use crate::use_cases::lookups::own_session;
use crate::use_cases::radar::Radar;
use crate::use_cases::worktrees::scene::{PoolScene, holder};
use crate::work::Work;

/// One holder seen in one worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeBeatInput {
    /// The worktree.
    pub worktree: WorktreeName,
    /// The session holding it, or whose agent holds it.
    pub session: SessionId,
    /// The agent of the session that holds it; the session itself when `None`.
    pub agent: Option<AgentKey>,
    /// When the holder was last seen in it; a time after now counts as now.
    pub seen_at: OffsetDateTime,
    /// The branch the worktree is on; `None` on a detached head, or when the machine could not
    /// read it.
    pub branch: Option<BranchName>,
}

/// The beats to apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeatWorktreesInput {
    /// The caller's session sending them, which may beat for any of the caller's sessions.
    pub session: SessionId,
    /// The machine the pool lives on.
    pub machine: MachineId,
    /// The pool, on that machine.
    pub pool: PoolId,
    /// The repository the pool's worktrees are of, when the machine knows it.
    pub repo: Option<RepoId>,
    /// The beats.
    pub beats: Vec<WorktreeBeatInput>,
}

/// Applies a batch of beats of the caller's own pool, sent on behalf of any of the caller's
/// sessions and their agents. A hold is seen when a beat names its worktree and its holder; a beat
/// for a worktree that is free, or that another holder has, is answered as unknown and changes
/// nothing. Holds gone silent end before the beats are applied, whenever the beats were sent, so a
/// hold ends the same way whether the sweep or this request found it silent.
///
/// A beat that names the branch its worktree is on, for a hold that names a work item, records that
/// branch on the caller's live claim on the item, if there is one, as the claim's branch in the
/// pool's repository, learned from that worktree of that pool. Nothing is recorded for a hold that
/// names no item, a beat answered as unknown, a beat without a branch, or a pool whose repository
/// is not named or not one the project lists, nor while the project's stored settings do not parse:
/// the holds are kept all the same. A branch the claim learned from a pull request it
/// still records, or from another worktree still held for the item, is kept; the same worktree
/// moves the branch it gave. A `BranchRecorded` event marks a change of branch, and the claim's
/// footprint of the repository, which measured the branch before, goes with what it made.
pub struct BeatWorktrees {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
    ref_schemes: Arc<RefSchemeRegistry>,
}

impl BeatWorktrees {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
            ref_schemes: deps.ref_schemes.clone(),
        }
    }

    /// Applies the beats; answers which holds they kept and which they named in vain, each pair of
    /// worktree and holder once, in the order first named.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when the sending session,
    /// or a session a beat names, is not the caller's; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: BeatWorktreesInput,
    ) -> Result<Beaten, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        own_session(&mut work, actor, input.session).await?;
        let sessions: BTreeSet<SessionId> = input.beats.iter().map(|beat| beat.session).collect();
        for session in sessions {
            own_session(&mut work, actor, session).await?;
        }
        let (beats, branches): (Vec<WorktreeBeat>, Vec<Option<BranchName>>) = input
            .beats
            .into_iter()
            .map(|beat| {
                let seen = WorktreeBeat {
                    worktree: beat.worktree,
                    holder: holder(beat.session, beat.agent),
                    seen_at: beat.seen_at.min(now),
                };
                (seen, beat.branch)
            })
            .unzip();
        let key = PoolKey {
            member: actor.member,
            machine: input.machine,
            pool: input.pool,
        };
        let mut scene = PoolScene::load(&mut work, &key, now).await?;
        let beaten = scene.apply(decide_beat(&scene.pool, &beats));
        let worked = worked_on(&scene.pool, &beats, &branches);
        scene.save(&mut work, now).await?;
        if let Some(repo) = input.repo.filter(|_| !worked.is_empty()) {
            self.record_branches(&mut work, actor, &key, &repo, worked, now)
                .await?;
        }
        work.commit(&*self.notifier).await?;
        Ok(beaten)
    }

    /// Records each worktree's branch on the caller's live claim on the item its hold names, in a
    /// repository the project lists; records none when the stored settings do not parse.
    async fn record_branches(
        &self,
        work: &mut Work,
        actor: &Actor,
        key: &PoolKey,
        repo: &RepoId,
        worked: BTreeMap<WorktreeName, (ItemId, BranchName)>,
        now: OffsetDateTime,
    ) -> Result<(), AppError> {
        let settings = match work.project_settings(&self.hot_rules).await {
            Ok(settings) => settings,
            Err(AppError::StoredSettings(_)) => return Ok(()),
            Err(error) => return Err(error),
        };
        if settings.repo(repo).is_none() {
            return Ok(());
        }
        let radar = Radar {
            ids: &*self.ids,
            schemes: &self.ref_schemes,
            settings: &settings,
            now,
        };
        for (worktree, (item, branch)) in worked {
            let worktree = WorktreeRef::of(key, &worktree);
            radar
                .record_worktree_branch(work, actor.member, item, repo, &branch, worktree)
                .await?;
        }
        Ok(())
    }
}

/// Each worktree whose hold, as `pool` stands after the beats, is held by the holder a beat named
/// and names a work item, with that item and the branch named by the last of its beats that named
/// one.
fn worked_on(
    pool: &WorktreePool,
    beats: &[WorktreeBeat],
    branches: &[Option<BranchName>],
) -> BTreeMap<WorktreeName, (ItemId, BranchName)> {
    let mut worked = BTreeMap::new();
    for (beat, branch) in beats.iter().zip(branches) {
        let item = pool
            .hold(&beat.worktree)
            .filter(|hold| hold.holder == beat.holder)
            .and_then(|hold| hold.item.id());
        if let (Some(item), Some(branch)) = (item, branch) {
            worked.insert(beat.worktree.clone(), (item, branch.clone()));
        }
    }
    worked
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use yw_domain::ids::ItemId;
    use yw_domain::slot::Purpose;
    use yw_domain::worktree::{AgentKey, HoldItem, Holder, KeptHold, WorktreeHolder};

    use super::*;
    use crate::use_cases::testing::{Env, document};
    use crate::use_cases::{
        ClaimItem, ClaimItemInput, TakeWorktree, TakeWorktreeInput, TickWorktrees, TookWorktree,
    };

    fn machine() -> MachineId {
        MachineId::parse("0123456789abcdef0123456789abcdef").unwrap()
    }

    fn pool() -> PoolId {
        PoolId::parse("a1b2c3").unwrap()
    }

    fn worktree() -> WorktreeName {
        WorktreeName::parse("worktree1").unwrap()
    }

    fn agent() -> AgentKey {
        AgentKey::parse("agent-1").unwrap()
    }

    /// Alice claims `item` and her agent takes a worktree of her pool for it.
    async fn held_for(env: &Env, item: ItemId) {
        ClaimItem::new(&env.deps)
            .execute(
                &env.alice.actor,
                ClaimItemInput {
                    branches: Default::default(),
                    wide: None,
                    item,
                    session: env.alice.session,
                    areas: Vec::new(),
                    kind: None,
                },
            )
            .await
            .unwrap();
        let took = TakeWorktree::new(&env.deps)
            .execute(
                &env.alice.actor,
                TakeWorktreeInput {
                    session: env.alice.session,
                    machine: machine(),
                    pool: pool(),
                    names: vec![worktree()],
                    agent: Some(agent()),
                    purpose: Purpose::parse("fix the totals").unwrap(),
                    item: HoldItem::Named(item),
                },
            )
            .await
            .unwrap();
        assert!(matches!(took, TookWorktree::Took { .. }), "{took:?}");
    }

    /// Stores settings for the project that name a hot-file rule kind this build does not know,
    /// as a rollback to an older build leaves them.
    async fn store_settings_that_do_not_parse(env: &Env) {
        let unknown = r#"{"hot": [{"paths": ["**/*.lock"], "kind": "rebuild-on-merge"}]}"#;
        let mut tx = env.deps.store.begin().await.unwrap();
        tx.put_settings(env.project, &document(unknown))
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn settings_that_do_not_parse_keep_the_hold_a_beat_names_and_record_no_branch() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#1").await;
        held_for(&env, item).await;
        store_settings_that_do_not_parse(&env).await;
        env.advance(Duration::minutes(15));

        let beaten = BeatWorktrees::new(&env.deps)
            .execute(
                &env.alice.actor,
                BeatWorktreesInput {
                    session: env.alice.session,
                    machine: machine(),
                    pool: pool(),
                    repo: Some(RepoId::implicit()),
                    beats: vec![WorktreeBeatInput {
                        worktree: worktree(),
                        session: env.alice.session,
                        agent: Some(agent()),
                        seen_at: env.now(),
                        branch: Some(BranchName::parse("alice/1-totals").unwrap()),
                    }],
                },
            )
            .await
            .unwrap();
        let holder = Holder::Agent {
            session: env.alice.session,
            agent: agent(),
        };
        assert_eq!(
            beaten.kept,
            [KeptHold {
                held: WorktreeHolder {
                    worktree: worktree(),
                    holder,
                },
                item: HoldItem::Named(item),
            }]
        );
        let mut tx = env.deps.store.begin().await.unwrap();
        let claim = tx.claim(env.project, item).await.unwrap().unwrap();
        assert!(claim.branches.is_empty(), "no branch is recorded");
        drop(tx);

        env.advance(Duration::minutes(15));
        let before = env.events().await.len();
        let swept = TickWorktrees::new(&env.deps).execute().await.unwrap();
        assert!(swept.failed.is_empty());
        assert!(
            env.kinds_after(before).await.is_empty(),
            "the beat kept the hold: thirty minutes after the take, fifteen after the beat"
        );
    }
}
