//! Deployments and what they carry. The merge commit of each pull request yw heard was merged is
//! read once and kept for each item the pull request is the work of. One the tracker says was not
//! merged is kept as having none and is not read again for that item; once a read for another item
//! shows the merge commit, it is kept for both. One the tracker refuses to show, does not answer or
//! answers in a shape yw cannot read is kept with its merge commit unread, and the reading goes on
//! with the next merge: each later pass reads a bounded number of those again, the one left unread
//! longest ago first, until the tracker answers. Only a refused token or a limit on it stops the
//! reading. Each repository's deployments are read since the last pass, and their statuses until
//! one says how they ended; a deployment that succeeded is the newest of its environment until
//! another succeeds there. For the newest of each environment, the commits holds wait for and the
//! merge commits not yet seen there are asked about once each, before any transaction opens; then,
//! in one transaction per deployment, the deployment, the answers and the commits it carried are
//! kept, and the holds it meets are lifted: a commit waited for that it contains, or another
//! item's work deployed there once every merged pull request of that item reached it, none of them
//! with its merge commit unread. Deployments are read only in a pass whose reading of the merges
//! ran to its end.

use std::collections::BTreeSet;

use async_trait::async_trait;
use time::Duration;

use yw_domain::commit::CommitSha;
use yw_domain::event::EventKind;
use yw_domain::ids::{EventId, ItemId};
use yw_domain::item::{Environment, HoldKind, ItemMilestone, UntilCommit, UntilItem};
use yw_domain::settings::TrackedRepo;
use yw_domain::tracker::{IssueNumber, TrackerRepo};

use super::Ingest;
use super::cursor::{self, Cursor};
use crate::error::AppError;
use crate::ports::{
    Conditional, DeploymentProgress, DeploymentState, IssueAt, MergedPull, PULLS_CURSOR,
    SeenDeployment,
};
use crate::use_cases::apply_fact::{DeploymentFact, lift_by_deployment};
use crate::use_cases::reader_pass::{PassRun, PassStep, StepFault, StepResult, ends_the_step};
use crate::work::Work;

/// How many merge events one pass reads at most.
const MERGES_A_PASS: usize = 200;

/// How many pull requests whose merge commit is unread one pass reads again at most.
const UNREAD_A_PASS: usize = 20;

/// How long a deployment's statuses are read for before yw stops waiting for it to end.
const PENDING_FOR: Duration = Duration::days(1);

/// Reads the merge commit of each pull request yw heard was merged.
pub(super) struct PullsStep<'a> {
    ingest: &'a Ingest,
}

impl<'a> PullsStep<'a> {
    pub(super) const fn new(ingest: &'a Ingest) -> Self {
        Self { ingest }
    }

    /// Reads the merge commit of `kept` again, sending the tag kept with it: the pull as it is to
    /// be kept, with its commit, as not merged, or, when the tracker refuses to show it, does not
    /// answer or answers in a shape yw cannot read, with its merge commit unread.
    ///
    /// `kept` is one without a merge commit: its tag is that of an answer that the pull was not
    /// merged, which is what an unchanged answer is kept as.
    ///
    /// # Errors
    /// [`StepFault`] when the tracker's answer stops the whole pass.
    async fn read(&self, run: &mut PassRun<'_>, kept: MergedPull) -> Result<MergedPull, StepFault> {
        let ingest = self.ingest;
        let pull = IssueAt {
            repo: kept.repo.clone(),
            number: kept.number,
        };
        let (merge_commit, etag, unread_at) = match ingest
            .reads
            .merge_commit(&run.token, &pull, kept.etag.as_ref())
            .await
        {
            Ok(read) => {
                run.spent(read.allowance);
                match read.value {
                    Conditional::Changed { value, etag } => (value, etag, None),
                    Conditional::Unchanged => (None, kept.etag, None),
                }
            }
            Err(error) if ends_the_step(&error) => return Err(error.into()),
            Err(error) => {
                tracing::warn!(
                    pull = %pull.repo.issue(pull.number),
                    error = %error,
                    "the tracker did not show a merged pull request"
                );
                (None, kept.etag, Some(ingest.clock.now()))
            }
        };
        Ok(MergedPull {
            merge_commit,
            etag,
            unread_at,
            ..kept
        })
    }

    /// Reads again the merge commits the tracker refused to show before this pass, each pull
    /// request once: the answer is kept for every item whose row of it is unread, and a merge
    /// commit for every item whose row has none.
    async fn read_unread(&self, run: &mut PassRun<'_>) -> StepResult {
        let unread = {
            let mut look = self.ingest.store.read().await?;
            look.unread_tracker_pulls(run.project, UNREAD_A_PASS)
                .await?
        };
        let mut asked = BTreeSet::new();
        for pull in unread {
            if !asked.insert((pull.repo.clone(), pull.number)) {
                continue;
            }
            let read = self.read(run, pull).await?;
            let mut work = Work::begin_unattended(&*self.ingest.store, run.project).await?;
            let of_each_item = work
                .tracker_pull_items(run.project, &read.repo, read.number)
                .await?;
            for row in of_each_item.iter().filter(|row| row.unread_at.is_some()) {
                work.put_tracker_pull(run.project, &of_item(&read, row.item))
                    .await?;
            }
            share_merge_commit(&mut work, run, &read).await?;
            work.commit_quietly().await?;
        }
        Ok(())
    }

    /// The merged pull request `number` of `repo` as it is to be kept for `item`, `None` when what
    /// is kept for it stands. What another item's row says of the merge commit is taken from
    /// there; the tracker is asked when no row says anything of it.
    ///
    /// # Errors
    /// [`StepFault`] when the store fails or the tracker's answer stops the whole pass.
    async fn heard(
        &self,
        run: &mut PassRun<'_>,
        repo: TrackerRepo,
        number: IssueNumber,
        item: ItemId,
    ) -> Result<Option<MergedPull>, StepFault> {
        let of_each_item = {
            let mut look = self.ingest.store.read().await?;
            look.tracker_pull_items(run.project, &repo, number).await?
        };
        let own = of_each_item.iter().find(|row| row.item == item);
        if own.is_some_and(is_settled_or_unread) {
            return Ok(None);
        }
        if let Some(other) = of_each_item.iter().find(|row| is_settled_or_unread(row)) {
            return Ok(Some(of_item(other, item)));
        }
        let kept = own.cloned().unwrap_or(MergedPull {
            repo,
            number,
            item,
            merge_commit: None,
            etag: None,
            unread_at: None,
        });
        self.read(run, kept).await.map(Some)
    }
}

/// Keeps the merge commit `read` carries for every item that has a row of the pull request without
/// one: a merge commit stands whatever an earlier read said. Nothing when `read` carries none.
async fn share_merge_commit(
    work: &mut Work,
    run: &PassRun<'_>,
    read: &MergedPull,
) -> Result<(), AppError> {
    if read.merge_commit.is_none() {
        return Ok(());
    }
    let of_each_item = work
        .tracker_pull_items(run.project, &read.repo, read.number)
        .await?;
    for row in of_each_item.iter().filter(|row| row.merge_commit.is_none()) {
        work.put_tracker_pull(run.project, &of_item(read, row.item))
            .await?;
    }
    Ok(())
}

/// Whether the merge commit of the pull is kept, or is read again by each pass until the tracker
/// shows it. Neither holds for one the tracker said was not merged.
const fn is_settled_or_unread(pull: &MergedPull) -> bool {
    pull.merge_commit.is_some() || pull.unread_at.is_some()
}

/// The same merged pull request as the work of `item`.
fn of_item(pull: &MergedPull, item: ItemId) -> MergedPull {
    MergedPull {
        item,
        ..pull.clone()
    }
}

#[async_trait]
impl PassStep for PullsStep<'_> {
    fn name(&self) -> String {
        PULLS_CURSOR.to_owned()
    }

    async fn run(&self, run: &mut PassRun<'_>) -> StepResult {
        self.read_unread(run).await?;
        let ingest = self.ingest;
        let store = &*ingest.store;
        let after = {
            let mut look = store.read().await?;
            look.tracker_cursor(run.project, PULLS_CURSOR)
                .await?
                .and_then(|text| text.parse::<u64>().ok())
                .map(EventId)
        };
        let merges = {
            let mut look = store.read().await?;
            look.events_of_kinds(
                run.project,
                &["pr_merged"],
                (
                    time::OffsetDateTime::UNIX_EPOCH,
                    ingest.clock.now() + Duration::days(1),
                ),
                after,
                MERGES_A_PASS,
            )
            .await?
        };
        let tracked: Vec<&TrackerRepo> = run.tracker.repos().iter().map(|t| &t.repo).collect();
        let mut last = after;
        for event in merges {
            let EventKind::PrMerged(merged) = &event.kind else {
                last = Some(event.id);
                continue;
            };
            let repo = TrackerRepo::parse(merged.pr.repo_path()).ok();
            let number = IssueNumber::new(merged.pr.number()).ok();
            let (Some(repo), Some(number)) = (repo, number) else {
                last = Some(event.id);
                continue;
            };
            if !tracked.contains(&&repo) {
                last = Some(event.id);
                continue;
            }
            let Some(heard) = self.heard(run, repo, number, merged.item).await? else {
                last = Some(event.id);
                continue;
            };
            let mut work = Work::begin_unattended(store, run.project).await?;
            work.put_tracker_pull(run.project, &heard).await?;
            share_merge_commit(&mut work, run, &heard).await?;
            work.put_tracker_cursor(
                run.project,
                PULLS_CURSOR,
                &event.id.get().to_string(),
                ingest.clock.now(),
            )
            .await?;
            work.commit_quietly().await?;
            last = None;
        }
        if let Some(last) = last.filter(|last| Some(*last) != after) {
            let mut work = Work::begin_unattended(store, run.project).await?;
            work.put_tracker_cursor(
                run.project,
                PULLS_CURSOR,
                &last.get().to_string(),
                ingest.clock.now(),
            )
            .await?;
            work.commit_quietly().await?;
        }
        Ok(())
    }
}

/// Reads one repository's deployments, and lifts the holds they meet.
pub(super) struct DeploymentsStep<'a> {
    ingest: &'a Ingest,
    tracked: TrackedRepo,
}

/// What a deployment carries, worked out before its transaction opens.
struct Carried {
    /// The deployment, as it is to be kept.
    deployment: SeenDeployment,
    /// Every answer of whether it contains a commit, the ones asked now among them.
    checks: Vec<(CommitSha, bool)>,
    /// The fact to apply, when it meets a hold.
    fact: Option<DeploymentFact>,
}

impl<'a> DeploymentsStep<'a> {
    pub(super) const fn new(ingest: &'a Ingest, tracked: TrackedRepo) -> Self {
        Self { ingest, tracked }
    }

    /// Reads the deployments made since the last pass, and keeps the new ones as pending.
    async fn read_new(&self, run: &mut PassRun<'_>, name: &str) -> StepResult {
        let ingest = self.ingest;
        let store = &*ingest.store;
        let repo = &self.tracked.repo;
        let last = match cursor::load(store, run.project, name).await? {
            Some(last) => last,
            None => Cursor {
                since: cursor::first_pass(store, run).await? + cursor::OVERLAP,
                etag: None,
            },
        };
        let read = ingest
            .reads
            .deployments(
                &run.token,
                repo,
                last.read_from(cursor::OVERLAP),
                last.etag.as_ref(),
            )
            .await?;
        run.spent(read.allowance);
        let Conditional::Changed { value, etag } = read.value else {
            return Ok(());
        };
        let mut work = Work::begin_unattended(store, run.project).await?;
        for deployment in &value {
            if work
                .tracker_deployment(run.project, repo, deployment.id)
                .await?
                .is_some()
            {
                continue;
            }
            let Ok(environment) = Environment::parse(&deployment.environment) else {
                continue;
            };
            work.put_tracker_deployment(
                run.project,
                &SeenDeployment {
                    repo: repo.clone(),
                    id: deployment.id,
                    environment,
                    commit: deployment.sha.clone(),
                    created_at: deployment.created_at,
                    progress: DeploymentProgress::Pending,
                    statuses_etag: None,
                },
            )
            .await?;
        }
        let since = cursor::newest(
            value.iter().map(|deployment| deployment.created_at),
            last.since,
        );
        cursor::keep(&mut work, name, &Cursor { since, etag }, ingest.clock.now()).await?;
        work.commit_quietly().await?;
        Ok(())
    }

    /// Reads the statuses of the repository's pending deployments, and keeps each one that
    /// ended or succeeded as such.
    async fn read_statuses(&self, run: &mut PassRun<'_>) -> StepResult {
        let ingest = self.ingest;
        let store = &*ingest.store;
        let repo = &self.tracked.repo;
        let pending: Vec<SeenDeployment> = {
            let mut look = store.read().await?;
            look.pending_tracker_deployments(run.project, ingest.clock.now() - PENDING_FOR)
                .await?
                .into_iter()
                .filter(|seen| seen.repo == *repo)
                .collect()
        };
        let mut moved = Vec::new();
        for mut seen in pending {
            let read = ingest
                .reads
                .deployment_statuses(&run.token, repo, seen.id, seen.statuses_etag.as_ref())
                .await?;
            run.spent(read.allowance);
            let Conditional::Changed {
                value: statuses,
                etag,
            } = read.value
            else {
                continue;
            };
            let progress = statuses.first().map(|status| match status.state {
                DeploymentState::Success => DeploymentProgress::Succeeded,
                DeploymentState::Failure | DeploymentState::Error | DeploymentState::Inactive => {
                    DeploymentProgress::Ended
                }
                DeploymentState::InProgress
                | DeploymentState::Queued
                | DeploymentState::Pending => DeploymentProgress::Pending,
            });
            let progress = progress.unwrap_or(seen.progress);
            if progress != seen.progress || etag != seen.statuses_etag {
                seen.progress = progress;
                seen.statuses_etag = etag;
                moved.push(seen);
            }
        }
        if moved.is_empty() {
            return Ok(());
        }
        let mut work = Work::begin_unattended(store, run.project).await?;
        for seen in &moved {
            work.put_tracker_deployment(run.project, seen).await?;
        }
        work.commit_quietly().await?;
        Ok(())
    }

    /// What the newest deployment of an environment carries: each commit a hold waits for
    /// there and each merge commit not yet seen there, asked about when no answer is kept.
    async fn carried(
        &self,
        run: &mut PassRun<'_>,
        deployment: SeenDeployment,
    ) -> Result<Carried, StepFault> {
        let ingest = self.ingest;
        let store = &*ingest.store;
        let repo = &self.tracked.repo;
        let environment = &deployment.environment;
        let (holds, pulls) = {
            let mut look = store.read().await?;
            let holds = look.all_holds(run.project).await?;
            let pulls = look.tracker_pulls_in(run.project, repo).await?;
            (holds, pulls)
        };
        let mut waited: BTreeSet<CommitSha> = BTreeSet::new();
        let mut waited_items: BTreeSet<ItemId> = BTreeSet::new();
        for (_, hold) in &holds {
            match &hold.kind {
                HoldKind::UntilCommit(UntilCommit {
                    repo: held,
                    commit,
                    environment: there,
                }) if *held == self.tracked.id && there == environment => {
                    waited.insert(commit.clone());
                }
                HoldKind::UntilItem(UntilItem {
                    item,
                    reaches: ItemMilestone::Deployed(there),
                }) if there == environment => {
                    waited_items.insert(*item);
                }
                HoldKind::UntilItem(_) | HoldKind::UntilCommit(_) | HoldKind::NeedsPerson(_) => {}
            }
        }
        let mut asked: BTreeSet<CommitSha> = waited.clone();
        for pull in &pulls {
            let Some(commit) = &pull.merge_commit else {
                continue;
            };
            let reached = {
                let mut look = store.read().await?;
                look.tracker_reached(run.project, repo, commit).await?
            };
            if !reached.contains(environment) {
                asked.insert(commit.clone());
            }
        }
        let mut checks = Vec::new();
        for commit in asked {
            let kept = {
                let mut look = store.read().await?;
                look.tracker_commit_check(run.project, repo, &commit, &deployment.commit)
                    .await?
            };
            let contained = match kept {
                Some(contained) => contained,
                None if commit == deployment.commit => true,
                None => {
                    let read = ingest
                        .reads
                        .contains(&run.token, repo, &commit, &deployment.commit)
                        .await?;
                    run.spent(read.allowance);
                    read.value
                }
            };
            checks.push((commit, contained));
        }
        let contains: BTreeSet<CommitSha> = checks
            .iter()
            .filter(|(commit, contained)| *contained && waited.contains(commit))
            .map(|(commit, _)| commit.clone())
            .collect();
        let wanted = !waited.is_empty() || !waited_items.is_empty();
        let fact = wanted.then(|| DeploymentFact {
            repo: self.tracked.id.clone(),
            environment: environment.clone(),
            commit: deployment.commit.clone(),
            contains,
            reached: waited_items,
        });
        Ok(Carried {
            deployment,
            checks,
            fact,
        })
    }

    /// Keeps what `carried` says, and lifts the holds it meets, in one transaction.
    async fn apply(&self, run: &PassRun<'_>, carried: Carried) -> Result<(), AppError> {
        let ingest = self.ingest;
        let now = ingest.clock.now();
        let repo = &self.tracked.repo;
        let deployment = &carried.deployment;
        let mut work = Work::begin_unattended(&*ingest.store, run.project).await?;
        for (commit, contained) in &carried.checks {
            work.put_tracker_commit_check(
                run.project,
                repo,
                commit,
                &deployment.commit,
                *contained,
            )
            .await?;
            if *contained {
                work.put_tracker_reached(run.project, repo, commit, &deployment.environment, now)
                    .await?;
            }
        }
        work.put_tracker_reached(
            run.project,
            repo,
            &deployment.commit,
            &deployment.environment,
            now,
        )
        .await?;
        if let Some(mut fact) = carried.fact {
            let mut reached = BTreeSet::new();
            for item in std::mem::take(&mut fact.reached) {
                if item_reached(&mut work, run, item, &deployment.environment).await? {
                    reached.insert(item);
                }
            }
            fact.reached = reached;
            if !fact.contains.is_empty() || !fact.reached.is_empty() {
                lift_by_deployment(&mut work, run.project, &fact, now).await?;
            }
        }
        work.commit(&*ingest.notifier).await
    }
}

/// Whether every merged pull request of `item` kept with its merge commit reached
/// `environment`, there being at least one and none whose merge commit is still unread.
async fn item_reached(
    work: &mut Work,
    run: &PassRun<'_>,
    item: ItemId,
    environment: &Environment,
) -> Result<bool, AppError> {
    let pulls = work.tracker_pulls_of(run.project, item).await?;
    let mut any = false;
    for pull in pulls {
        if pull.unread_at.is_some() {
            return Ok(false);
        }
        let Some(commit) = &pull.merge_commit else {
            continue;
        };
        any = true;
        if !work
            .tracker_reached(run.project, &pull.repo, commit)
            .await?
            .contains(environment)
        {
            return Ok(false);
        }
    }
    Ok(any)
}

#[async_trait]
impl PassStep for DeploymentsStep<'_> {
    fn name(&self) -> String {
        format!("deployments {}", self.tracked.repo)
    }

    /// The merged pull requests: an item whose merged pull request is not kept yet would be
    /// judged from the rest of its work, so deployments are read only once the merges were.
    fn relies_on(&self) -> Option<String> {
        Some(PullsStep::new(self.ingest).name())
    }

    async fn run(&self, run: &mut PassRun<'_>) -> StepResult {
        let name = self.name();
        self.read_new(run, &name).await?;
        self.read_statuses(run).await?;
        let latest = {
            let mut look = self.ingest.store.read().await?;
            look.latest_tracker_deployments(run.project, &self.tracked.repo)
                .await?
        };
        let mut carried = Vec::with_capacity(latest.len());
        for deployment in latest {
            carried.push(self.carried(run, deployment).await?);
        }
        for one in carried {
            self.apply(run, one).await?;
        }
        Ok(())
    }
}
