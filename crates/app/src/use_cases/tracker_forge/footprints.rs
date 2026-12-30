//! What each branch of the live claims changes against its base in one repository, measured once
//! and recorded as the footprint there of every claim on the branch. A branch a pull request merged
//! into that base holds nothing but work in the base while it stands at the commit it was merged at,
//! unless an open pull request proposes it again: it is not compared, and no claim on it keeps a
//! footprint of it. The tag of a comparison cannot tell that, since the tracker's answer names the
//! base's tip: the tag changes whenever the base moves, the merge of the branch itself included.

use async_trait::async_trait;

use yw_domain::claim::Claim;
use yw_domain::radar::{BranchName, Footprint, FootprintBase, FootprintReport};
use yw_domain::repo::RepoId;
use yw_domain::settings::TrackedRepo;

use super::Forge;
use super::record::answered;
use crate::ports::{BranchMeasure, ComparedBranch, Conditional, Etag, SeenPull};
use crate::use_cases::radar::FootprintRecorded;
use crate::use_cases::reader_pass::{PassRun, PassStep, StepFault, StepResult};
use crate::work::Work;

/// What a comparison came to.
enum Compared {
    /// It could not be had; the next pass asks again.
    Unknown,
    /// The tracker has no such branch any more; the last footprint stands until the claim ends.
    Gone,
    /// It is what the tag of the last comparison stands for, and was recorded then.
    Unchanged,
    /// What the branch changes, with the tag of the answer.
    Measured(BranchMeasure, Option<Etag>),
}

/// How a branch stands to the base it is compared with.
enum Standing {
    /// The tracker did not say; the next pass asks again.
    Unknown,
    /// All it changed was merged into the base, so it is not compared, and a footprint a claim on
    /// it has goes.
    InBase,
    /// It may hold work the base lacks.
    Apart,
}

/// A branch to compare with its base, and the live claims whose work is on it, at least one, in the
/// pass's order.
struct ClaimedBranch<'a> {
    compared: ComparedBranch,
    /// Whether an open pull request proposes it.
    proposed: bool,
    claims: Vec<&'a Claim>,
}

impl ClaimedBranch<'_> {
    /// Whether one of its claims has no footprint of this comparison in `repo` among `footprints`,
    /// or one that does not say how far the branch is from its base: it is owed one, which only the
    /// whole comparison gives it.
    fn owes(&self, repo: &RepoId, footprints: &[Footprint]) -> bool {
        self.claims.iter().any(|claim| {
            !footprints.iter().any(|footprint| {
                footprint.item == claim.item
                    && footprint.repo == *repo
                    && footprint.branch == self.compared.branch
                    && footprint.base.branch == self.compared.base
                    && footprint.distance.is_some()
            })
        })
    }
}

/// Measures one repository's claimed branches.
pub(super) struct FootprintsStep<'a> {
    forge: &'a Forge,
    tracked: TrackedRepo,
}

impl<'a> FootprintsStep<'a> {
    pub(super) const fn new(forge: &'a Forge, tracked: TrackedRepo) -> Self {
        Self { forge, tracked }
    }

    /// Whether the work of `branch` is in its base. It is when a stored pull request merged the
    /// branch into that base and the branch still stands at the commit it was merged at; never while
    /// an open pull request proposes it. A deleted branch may have held more than was merged, so it
    /// is not taken for one. The tracker is asked only when a pull request merged the branch into
    /// that base and none is open.
    async fn standing(
        &self,
        run: &mut PassRun<'_>,
        branch: &ClaimedBranch<'_>,
    ) -> Result<Standing, StepFault> {
        if branch.proposed {
            return Ok(Standing::Apart);
        }
        let forge = self.forge;
        let repo = &self.tracked.repo;
        let compared = &branch.compared;
        let merged_at = {
            let mut read = forge.store.read().await?;
            read.merged_forge_heads(run.project, repo, compared).await?
        };
        if merged_at.is_empty() {
            return Ok(Standing::Apart);
        }
        let name = &compared.branch;
        let result = forge.reads.branch_head(&run.token, repo, name).await;
        Ok(
            match answered(run, || format!("branch {repo} {name}"), result)? {
                None => Standing::Unknown,
                Some(Some(head)) if merged_at.contains(&head) => Standing::InBase,
                Some(_) => Standing::Apart,
            },
        )
    }

    /// What `branch` changes, asked with the tag of its last comparison unless one of its claims has
    /// no footprint of it among `footprints`.
    async fn compare(
        &self,
        run: &mut PassRun<'_>,
        branch: &ClaimedBranch<'_>,
        footprints: &[Footprint],
    ) -> Result<Compared, StepFault> {
        let forge = self.forge;
        let repo = &self.tracked.repo;
        let compared = &branch.compared;
        let etag = if branch.owes(&self.tracked.id, footprints) {
            None
        } else {
            let mut read = forge.store.read().await?;
            read.forge_comparison(run.project, repo, compared).await?
        };
        let result = forge
            .reads
            .compare(
                &run.token,
                repo,
                &compared.base,
                &compared.branch,
                etag.as_ref(),
            )
            .await;
        let what = || format!("compare {repo} {}...{}", compared.base, compared.branch);
        Ok(match answered(run, what, result)? {
            None => Compared::Unknown,
            Some(Conditional::Unchanged) if etag.is_none() => {
                run.could_not_read(format!(
                    "compare {repo} {}...{}",
                    compared.base, compared.branch
                ));
                Compared::Unknown
            }
            Some(Conditional::Unchanged) => Compared::Unchanged,
            Some(Conditional::Changed { value: None, .. }) => Compared::Gone,
            Some(Conditional::Changed {
                value: Some(measure),
                etag,
            }) => Compared::Measured(measure, etag),
        })
    }

    /// Records `measure` as the footprint of each claim on `branch`, and keeps the comparison's tag
    /// once a footprint is stored, in one unit. A claim that ended or left the branch meanwhile
    /// takes no footprint and keeps none from the others.
    async fn record(
        &self,
        run: &PassRun<'_>,
        branch: &ClaimedBranch<'_>,
        measure: &BranchMeasure,
        etag: Option<Etag>,
    ) -> StepResult {
        let forge = self.forge;
        let compared = &branch.compared;
        let mut work = Work::begin_unattended(&*forge.store, run.project).await?;
        let mut stored = false;
        for claim in &branch.claims {
            let report = FootprintReport {
                item: claim.item,
                repo: self.tracked.id.clone(),
                branch: compared.branch.clone(),
                base: FootprintBase {
                    branch: compared.base.clone(),
                    sha: measure.base_sha.clone(),
                    at: measure.base_at,
                },
                distance: Some(measure.distance),
                paths: measure.paths.clone(),
                truncated: measure.truncated,
            };
            match forge
                .footprints
                .apply(&mut work, run.settings, &report)
                .await?
            {
                FootprintRecorded::Stored { .. } => stored = true,
                FootprintRecorded::NotStored(why) => {
                    tracing::info!(item = %claim.item, branch = %compared.branch, why = ?why, "a measured branch was not kept as a footprint");
                }
            }
        }
        if let (true, Some(etag)) = (stored, etag) {
            work.put_forge_comparison(run.project, &self.tracked.repo, compared, &etag)
                .await?;
        }
        work.commit(&*forge.notifier).await?;
        Ok(())
    }

    /// Drops the footprint each claim on `branch` has of it among `footprints`, in one unit: what
    /// the branch changed is in the base.
    async fn withdraw(
        &self,
        run: &PassRun<'_>,
        branch: &ClaimedBranch<'_>,
        footprints: &[Footprint],
    ) -> StepResult {
        let forge = self.forge;
        let (repo, name) = (&self.tracked.id, &branch.compared.branch);
        let measured: Vec<&Footprint> = footprints
            .iter()
            .filter(|footprint| footprint.repo == *repo && footprint.branch == *name)
            .filter(|footprint| {
                branch
                    .claims
                    .iter()
                    .any(|claim| claim.item == footprint.item)
            })
            .collect();
        if measured.is_empty() {
            return Ok(());
        }
        let mut work = Work::begin_unattended(&*forge.store, run.project).await?;
        for footprint in measured {
            forge
                .footprints
                .withdraw(&mut work, run.settings, footprint.item, repo, name)
                .await?;
        }
        work.commit(&*forge.notifier).await?;
        Ok(())
    }
}

/// The base `branch` is measured against: the base of the open pull request from the
/// repository's own branch of that name, never a fork's.
fn pull_base(open: &[SeenPull], branch: &BranchName) -> Option<BranchName> {
    open.iter()
        .find(|seen| seen.pull.own_branch().as_ref() == Some(branch))
        .and_then(|seen| BranchName::parse(&seen.pull.base_ref).ok())
}

#[async_trait]
impl PassStep for FootprintsStep<'_> {
    fn name(&self) -> String {
        format!("footprints {}", self.tracked.repo)
    }

    async fn run(&self, run: &mut PassRun<'_>) -> StepResult {
        let forge = self.forge;
        let now = forge.clock.now();
        let stale_after = run.settings.stale_after();
        let (claims, footprints, open) = {
            let mut read = forge.store.read().await?;
            let claims: Vec<Claim> = read
                .claims(run.project)
                .await?
                .into_iter()
                .filter(|claim| claim.is_live(now, stale_after))
                .collect();
            let footprints = read.footprints(run.project).await?;
            let open = read
                .open_forge_pulls(run.project, &self.tracked.repo)
                .await?;
            (claims, footprints, open)
        };
        let mut default: Option<Option<BranchName>> = None;
        let mut branches: Vec<ClaimedBranch<'_>> = Vec::new();
        let mut whole = true;
        for claim in &claims {
            let Some(branch) = claim.branch(&self.tracked.id) else {
                continue;
            };
            let proposed_to = pull_base(&open, branch);
            let proposed = proposed_to.is_some();
            let base = match proposed_to {
                Some(base) => Some(base),
                None => {
                    if default.is_none() {
                        default = Some(forge.default_branch(run, &self.tracked.repo).await?);
                    }
                    default.clone().flatten()
                }
            };
            let Some(base) = base else {
                whole = false;
                continue;
            };
            let compared = ComparedBranch {
                base,
                branch: branch.clone(),
            };
            match branches.iter_mut().find(|known| known.compared == compared) {
                Some(known) => known.claims.push(claim),
                None => branches.push(ClaimedBranch {
                    compared,
                    proposed,
                    claims: vec![claim],
                }),
            }
        }
        // The footprints of merged branches go before any branch is measured, so that none is found
        // to collide with work that is in the base.
        let mut apart = Vec::new();
        for branch in branches {
            match self.standing(run, &branch).await? {
                Standing::Unknown => whole = false,
                Standing::InBase => self.withdraw(run, &branch, &footprints).await?,
                Standing::Apart => apart.push(branch),
            }
        }
        let mut measured = Vec::new();
        for branch in apart {
            match self.compare(run, &branch, &footprints).await? {
                Compared::Unknown => whole = false,
                Compared::Gone => {}
                Compared::Unchanged => measured.push(branch.compared),
                Compared::Measured(measure, etag) => {
                    self.record(run, &branch, &measure, etag).await?;
                    measured.push(branch.compared);
                }
            }
        }
        if whole {
            let mut work = Work::begin_unattended(&*forge.store, run.project).await?;
            work.forget_forge_comparisons_except(run.project, &self.tracked.repo, &measured)
                .await?;
            work.commit_quietly().await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use time::{Duration, OffsetDateTime};

    use yw_domain::commit::CommitSha;
    use yw_domain::event::EventKind;
    use yw_domain::ids::ItemId;
    use yw_domain::paths::RelPath;
    use yw_domain::radar::BaseDistance;
    use yw_domain::tracker::{IssueNumber, PullEnd, TrackerRepo};

    use super::super::TrackerForgePass;
    use super::*;
    use crate::ports::{ForgePull, PullRead};
    use crate::use_cases::testing::credentials::MadeUpTokens;
    use crate::use_cases::testing::{Env, Person};
    use crate::use_cases::{ClaimItem, ClaimItemInput};

    fn tracked() -> TrackerRepo {
        TrackerRepo::parse("acme/widgets").unwrap()
    }

    fn branch(name: &str) -> BranchName {
        BranchName::parse(name).unwrap()
    }

    /// `who`'s claim on a new item, number `number`, whose work is on `on`.
    async fn claim_on(env: &Env, who: &Person, number: u64, on: &str) -> ItemId {
        let item = env.item(&format!("gh:acme/widgets#{number}")).await;
        ClaimItem::new(&env.deps)
            .execute(
                &who.actor,
                ClaimItemInput {
                    branches: [("widgets".to_owned(), branch(on))].into(),
                    item,
                    session: who.session,
                    areas: Vec::new(),
                    wide: None,
                    kind: None,
                },
            )
            .await
            .unwrap();
        item
    }

    /// Pull request `number` from `head`, at the one commit every branch here stands at, into
    /// `main`, stands at `end` on the tracker from now on.
    fn pull(env: &Env, number: u64, head: &str, end: Option<PullEnd>) {
        env.fakes.forge.put_pull(PullRead {
            pull: ForgePull {
                repo: tracked(),
                number: IssueNumber::new(number).unwrap(),
                title: None,
                end,
                draft: false,
                merged_at: end.map(|_| env.now()),
                updated_at: env.now(),
                author: None,
                head_ref: head.to_owned(),
                head_sha: CommitSha::parse("a1b2c3d4").unwrap(),
                head_repo: Some(tracked()),
                base_ref: "main".to_owned(),
            },
            mergeable: Some(true),
        });
    }

    /// `on` changes `path` against `main`, in one commit.
    fn changes(env: &Env, on: &str, path: &str) {
        stands(env, on, path, env.now(), 0);
    }

    /// `on` left `main` at `since`, changes `path` in one commit, and `main` got `behind` commits
    /// meanwhile.
    fn stands(env: &Env, on: &str, path: &str, since: OffsetDateTime, behind: u64) {
        let measure = BranchMeasure {
            distance: BaseDistance { ahead: 1, behind },
            base_sha: CommitSha::parse("0a0b0c0d").unwrap(),
            base_at: since,
            paths: [RelPath::parse(path).unwrap()].into(),
            truncated: false,
        };
        env.fakes
            .forge
            .put_measure(&tracked(), &branch("main"), &branch(on), measure);
    }

    async fn pass(env: &Env) {
        env.advance(Duration::minutes(2));
        let report = TrackerForgePass::under(&env.deps, Arc::new(MadeUpTokens(|| Ok(Some(1)))))
            .execute()
            .await
            .unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
    }

    /// The footprint `item`'s claim has, if it has one, with its paths.
    async fn kept(env: &Env, item: ItemId) -> Option<(Footprint, BTreeSet<RelPath>)> {
        let mut read = env.deps.store.read().await.unwrap();
        let repo = RepoId::parse("widgets").unwrap();
        read.footprint(env.project, item, &repo).await.unwrap()
    }

    /// The paths of the footprint `item`'s claim has, if it has one.
    async fn footprint(env: &Env, item: ItemId) -> Option<Vec<String>> {
        let stored = kept(env, item).await;
        stored.map(|(_, paths)| paths.iter().map(|path| path.as_str().to_owned()).collect())
    }

    /// How far the branch of `item`'s claim is from its base, as far as anybody measured it.
    async fn distance(env: &Env, item: ItemId) -> Option<BaseDistance> {
        kept(env, item)
            .await
            .and_then(|(footprint, _)| footprint.distance)
    }

    #[tokio::test]
    async fn a_base_that_moves_on_is_seen_and_is_no_news_of_the_branch() {
        let env = Env::new().await;
        env.read_the_tracker().await;
        let item = claim_on(&env, &env.bob, 1, "bob/refunds").await;
        let since = env.now();
        stands(&env, "bob/refunds", "refunds.rs", since, 0);
        pass(&env).await;
        stands(&env, "bob/refunds", "refunds.rs", since, 4);
        pass(&env).await;

        let apart = BaseDistance {
            ahead: 1,
            behind: 4,
        };
        assert_eq!(distance(&env, item).await, Some(apart));
        let told = env.kinds_after(0).await;
        let changed = |kind: &&EventKind| matches!(kind, EventKind::FootprintChanged(_));
        assert_eq!(told.iter().filter(changed).count(), 1);
    }

    #[tokio::test]
    async fn a_footprint_that_does_not_say_how_far_the_base_is_learns_it_though_the_branch_stands_still()
     {
        let env = Env::new().await;
        env.read_the_tracker().await;
        let item = claim_on(&env, &env.bob, 1, "bob/refunds").await;
        stands(&env, "bob/refunds", "refunds.rs", env.now(), 4);
        pass(&env).await;
        let (measured, paths) = kept(&env, item).await.unwrap();
        let unmeasured = Footprint {
            distance: None,
            ..measured.clone()
        };
        let mut work = Work::begin_unattended(&*env.deps.store, env.project)
            .await
            .unwrap();
        work.save_footprint(env.project, &unmeasured, &paths)
            .await
            .unwrap();
        work.commit_quietly().await.unwrap();
        assert_eq!(distance(&env, item).await, None);

        pass(&env).await;
        assert!(measured.distance.is_some());
        assert_eq!(distance(&env, item).await, measured.distance);
    }

    #[tokio::test]
    async fn the_last_footprint_of_a_deleted_branch_stands_though_a_pull_request_merged_it_once() {
        let env = Env::new().await;
        env.read_the_tracker().await;
        let item = claim_on(&env, &env.bob, 1, "bob/refunds").await;
        pull(&env, 7, "bob/refunds", None);
        pass(&env).await;
        pull(&env, 7, "bob/refunds", Some(PullEnd::Merged));
        pull(&env, 8, "bob/refunds", None);
        changes(&env, "bob/refunds", "rates.rs");
        pass(&env).await;

        pull(&env, 8, "bob/refunds", Some(PullEnd::Closed));
        env.fakes
            .forge
            .delete_branch(&tracked(), &branch("bob/refunds"));
        pass(&env).await;

        assert_eq!(
            footprint(&env, item).await,
            Some(vec!["rates.rs".to_owned()]),
            "no pull request brought it into main"
        );
    }

    #[tokio::test]
    async fn a_merged_branch_a_new_pull_request_proposes_again_is_measured_where_it_stands() {
        let env = Env::new().await;
        env.read_the_tracker().await;
        let item = claim_on(&env, &env.bob, 1, "bob/refunds").await;
        pull(&env, 7, "bob/refunds", None);
        changes(&env, "bob/refunds", "refunds.rs");
        pass(&env).await;

        pull(&env, 7, "bob/refunds", Some(PullEnd::Merged));
        pull(&env, 8, "bob/refunds", None);
        changes(&env, "bob/refunds", "rates.rs");
        pass(&env).await;

        assert_eq!(
            footprint(&env, item).await,
            Some(vec!["rates.rs".to_owned()]),
            "the merge was taken back, and its work waits in the open pull request"
        );
    }

    #[tokio::test]
    async fn a_branch_measured_in_the_pass_that_sees_another_merged_does_not_collide_with_it() {
        let env = Env::new().await;
        env.read_the_tracker().await;
        let alices = claim_on(&env, &env.alice, 1, "alice/rates").await;
        let bobs = claim_on(&env, &env.bob, 2, "bob/refunds").await;
        pull(&env, 7, "bob/refunds", None);
        changes(&env, "alice/rates", "rates.rs");
        changes(&env, "bob/refunds", "refunds.rs");
        pass(&env).await;

        pull(&env, 7, "bob/refunds", Some(PullEnd::Merged));
        changes(&env, "alice/rates", "refunds.rs");
        pass(&env).await;

        assert_eq!(
            footprint(&env, alices).await,
            Some(vec!["refunds.rs".to_owned()])
        );
        assert_eq!(footprint(&env, bobs).await, None);
        let found = env
            .kinds_after(0)
            .await
            .into_iter()
            .filter(|kind| matches!(kind, EventKind::OverlapFound(_)))
            .count();
        assert_eq!(found, 0, "what bob's branch changed is in main");
    }
}
