//! The open pull request of a run that waits for its person, before anybody works on it here again: that
//! it is still the run's to work on, and its branch brought back into a tree.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_run::{PublicationTarget, Workplace};
use yw_run_local::{CheckedPrStatus, GhForge, RunSettings, Standing, TreeError, Trees};

use super::super::agents::programs;
use super::super::journal::Journal;
use super::super::journal::record::{KeptWork, Record};
use super::super::wording::spent;
use super::crew::{Crew, Team};
use super::destination::GH;
use super::layout::{checkout_of, run_trees, runs_root};
use super::policy::{is_reviewed, pin_policy, saved_settings};
use super::reviewed::reconcile_review;
use super::tree::{missing_lease, pooled, release_tree, standalone_tree, take_slot};
use super::{passing, publication};
use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};

/// The time that finding the pull request and bringing its branch back may take. A tree that is let
/// go of in between, and what cleans up after it, takes none of it.
const TIME: Duration = Duration::from_secs(600);

/// What a process has to take a run up again with.
#[derive(Clone, Copy)]
pub(super) struct Taking<'a> {
    pub connection: &'a Connection,
    pub journal: &'a Journal,
    pub stop: &'a Arc<AtomicBool>,
    pub ctx: &'a Context,
}

/// A run's pull request that nobody merged or closed.
pub(super) struct OpenPull {
    /// What the run published last, or began from.
    pub target: PublicationTarget,
    /// The commit the forge shows now.
    pub head: CommitSha,
    forge: GhForge,
    deadline: Instant,
}

impl Taking<'_> {
    /// The pull request of the run in `record`, once its person has it; none when there is none, or when it
    /// was merged or closed, which is written down. What the run still has to give back to its person goes
    /// back first.
    pub async fn open_pull(&self, record: &mut Record) -> Result<Option<OpenPull>, Failure> {
        passing::give_back(self.connection, self.journal, record).await?;
        let Some((target, pull)) = record.in_a_pull() else {
            return Ok(None);
        };
        let (target, pull) = (target.clone(), pull.clone());
        let deadline = Instant::now() + TIME;
        let forge = GhForge::new(Path::new(GH), &record.checkout)
            .with_budget(deadline, Arc::clone(self.stop));
        let observed = forge
            .checked_pull(&target, &pull)
            .map_err(publication::forge_failure)?;
        if observed.status != CheckedPrStatus::Open {
            reconcile_review(self.connection, self.journal, record, &pull).await?;
            return Ok(None);
        }
        Ok(Some(OpenPull {
            target,
            head: observed.head,
            forge,
            deadline,
        }))
    }

    /// Who works for the run, by the settings it began with.
    pub fn team(&self, record: &mut Record) -> Result<Team, Failure> {
        let settings = saved_settings(record, &checkout_of(record)?)?;
        let programs = programs(&settings, is_reviewed(record), self.ctx)?;
        pin_policy(self.journal, record, &settings, Some(&programs))?;
        let crew = Crew::now(programs, record, &settings, self.ctx)?;
        Ok(Team::new(settings, Some(crew)))
    }

    /// Checks that the run holds its item still and that the `pull` request shows nothing but its work.
    /// When somebody else pushed there, the refusal ends with `so`.
    pub async fn is_the_runs(
        &self,
        record: &Record,
        settings: &RunSettings,
        pull: &OpenPull,
        so: &str,
    ) -> Result<(), Failure> {
        passing::verify_for_more(self.connection, record).await?;
        let OpenPull { target, head, .. } = pull;
        let is_the_runs = *head == target.head
            || match pull
                .forge
                .base_merged_by(target, head)
                .map_err(publication::forge_failure)?
            {
                Some(base) => run_trees(record)
                    .with_budget(pull.deadline, Arc::clone(self.stop))
                    .is_plain_merge(&settings.base, target, head, &base)
                    .map_err(not_brought_back)?,
                None => false,
            };
        if is_the_runs {
            return Ok(());
        }
        let key = record.progress.run.key();
        Err(Failure::refused(
            "run_branch_moved",
            format!("Somebody else pushed to the branch of run {key}, {so}"),
        ))
    }

    /// The trees of the run's checkout, once the run gave up the tree it was still to give up, has the one
    /// of the pool it is to work in, and holds its item again.
    pub async fn trees(&self, record: &mut Record, pull: &OpenPull) -> Result<Trees, Failure> {
        let trees = |record: &Record, deadline| {
            run_trees(record).with_budget(deadline, Arc::clone(self.stop))
        };
        let mut deadline = pull.deadline;
        if record.cleanup_pending {
            let until_then = trees(record, deadline);
            release_tree(self.connection, &until_then, self.journal, record, self.ctx).await?;
            deadline = Instant::now() + TIME;
        }
        if pooled(record) && record.lease.is_none() {
            take_slot(self.connection, self.ctx, self.journal, record, deadline).await?;
        }
        let trees = trees(record, deadline);
        // The server passes a claim to a run of the pool that has its tree.
        if let Err(failure) = passing::take_again(self.connection, self.journal, record).await {
            self.give_tree_back(&trees, record).await;
            return Err(failure);
        }
        Ok(trees)
    }

    /// Checks the run's branch out again, in its slot of the pool or in the tree that was its own.
    pub async fn bring_back(
        &self,
        trees: &Trees,
        record: &Record,
        standing: &Standing<'_>,
    ) -> Result<Workplace, Failure> {
        let tree = if pooled(record) {
            let lease = record.lease.as_ref().ok_or_else(missing_lease)?;
            lease.confirm(self.connection, self.ctx).await?;
            lease.check_local(&record.checkout, self.ctx)?;
            lease.path.clone()
        } else {
            let own = runs_root(&record.checkout).join(record.progress.run.key().as_str());
            standalone_tree(record, &own)?;
            own
        };
        trees
            .bring_back(&tree, pooled(record), standing)
            .map_err(not_brought_back)
    }

    /// Lets go of the tree of a run that is not taken up after all, and of the claim it took on for that.
    pub async fn give_tree_back(&self, trees: &Trees, record: &mut Record) {
        passing::give_back_or_owe(self.connection, self.journal, record).await;
        let given_back = release_tree(self.connection, trees, self.journal, record, self.ctx);
        if let Err(kept) = given_back.await {
            tracing::debug!(code = kept.code, "the tree of a run not taken up is kept");
        }
    }
}

/// Refuses a run that has spent one of its limits, which cannot do `what` any more.
pub(super) fn within_its_limits(record: &Record, what: &str) -> Result<(), Failure> {
    let run = &record.progress.run;
    let Some(limit) = run.limit_before_agent() else {
        return Ok(());
    };
    let (key, spent) = (run.key(), spent(limit));
    Err(Failure::refused(
        "run_limit_spent",
        format!("Run {key} cannot {what}: {spent}. Start a new run for it."),
    ))
}

/// The work that the run left on its branch, when the branch still stands there.
pub(super) fn left_here(record: &Record, pull: &OpenPull) -> Option<KeptWork> {
    let stands_at = stands_at(&record.checkout, &pull.target.branch);
    let kept = record.kept.as_ref();
    kept.filter(|kept| stands_at.as_ref() == Some(&kept.head))
        .cloned()
}

/// Where the run's branch stands on this machine, when git says.
pub(super) fn stands_at(checkout: &Path, branch: &BranchName) -> Option<CommitSha> {
    yw_run_local::branch_at(checkout, branch).unwrap_or_else(|error| {
        tracing::debug!(%error, "where the run's branch stands could not be read");
        None
    })
}

pub(super) fn not_brought_back(error: TreeError) -> Failure {
    let said = |why: &str| {
        sentence(&format!(
            "the run's branch could not be checked out again: {why}"
        ))
    };
    Failure::refused("run_branch_not_brought_back", said(&error.to_string()))
        .telling(said(&error.diagnostic()))
}
