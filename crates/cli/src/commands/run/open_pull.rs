//! The open pull request of a run that waits for its person, before anybody works on it here again: that
//! it is still the run's to work on, and its branch brought back into a tree.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_run::{PublicationTarget, Workplace};
use yw_run_local::{CheckedPrStatus, GhForge, RunSettings, Standing, TreeError, Trees, branch_at};

use super::super::agents::programs;
use super::super::journal::Journal;
use super::super::journal::record::{KeptWork, Record, SeenApart};
use super::super::wording::{by_hand, spent, without_its_agent};
use super::crew::{Crew, Team};
use super::destination::GH;
use super::gone_back::apart;
use super::layout::{checkout_of, run_trees, runs_root};
use super::policy::{is_reviewed, pin_policy, saved_settings};
use super::resume::Aim;
use super::reviewed::reconcile_review;
use super::saved::checkpoint;
use super::start::may_take_its_base;
use super::told_apart::{another_commit, goes_elsewhere, others_pushed, to_go_on_from};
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
    /// The branch it goes into on the forge now.
    pub base: BranchName,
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
        let look = |target: &PublicationTarget| forge.checked_pull(target, &pull);
        let (observed, goes) =
            publication::by_its_base_now(&target, look).map_err(publication::forge_failure)?;
        if observed.status != CheckedPrStatus::Open {
            reconcile_review(self.connection, self.journal, record, &pull).await?;
            return Ok(None);
        }
        let now = SeenApart {
            base: Some(goes.base.clone()).filter(|base| *base != target.base),
            head: record
                .apart
                .head
                .clone()
                .filter(|head| *head == observed.head && *head != target.head),
        };
        self.sees(record, now)?;
        Ok(Some(OpenPull {
            target,
            head: observed.head,
            base: goes.base,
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

    /// Writes down how the pull request was seen to have gone apart from the run.
    fn sees(&self, record: &mut Record, now: SeenApart) -> Result<(), Failure> {
        let is_news = record.apart != now;
        record.apart = now;
        if is_news {
            checkpoint(self.journal, record)?;
        }
        Ok(())
    }

    /// Writes down that others put commits on the `pull` request.
    fn sees_others(&self, record: &mut Record, pull: &OpenPull) -> Result<(), Failure> {
        let now = SeenApart {
            head: Some(pull.head.clone()),
            ..record.apart.clone()
        };
        self.sees(record, now)
    }

    /// Checks that the run, which is to go on for this `aim`, holds its item still and that the `pull` request
    /// shows nothing but its work. When somebody else pushed there, the refusal says `so` of what the run does
    /// not do.
    pub async fn is_the_runs(
        &self,
        record: &mut Record,
        settings: &RunSettings,
        pull: &OpenPull,
        aim: &Aim,
        so: &str,
    ) -> Result<(), Failure> {
        let again = aim.command(record.progress.run.key());
        passing::verify_for_more(self.connection, record, &again).await?;
        if self.shows_its_own(record, settings, pull)? {
            return Ok(());
        }
        self.sees_others(record, pull)?;
        // It goes on from no commit of others before it went back.
        Err(if record.progress.run.going_back().is_some() {
            apart(record)
        } else {
            others_pushed(record.progress.run.key(), pull, so)
        })
    }

    /// Has the run go on from what others put on the `pull` request, when its person agreed to just the
    /// `commit` that it shows.
    ///
    /// # Errors
    /// A [`Failure`] when nobody else put anything there, or it shows another commit.
    pub async fn goes_on_from(
        &self,
        record: &mut Record,
        settings: &RunSettings,
        pull: &mut OpenPull,
        commit: &CommitSha,
    ) -> Result<(), Failure> {
        let again = to_go_on_from(record.progress.run.key(), commit);
        passing::verify_for_more(self.connection, record, &again).await?;
        let has_published = record
            .publication
            .as_ref()
            .is_some_and(|attempt| attempt.published_in().is_some());
        let is_agreed_to = !has_published && pull.head == pull.target.head;
        if !is_agreed_to && self.shows_its_own(record, settings, pull)? {
            let key = record.progress.run.key();
            return Err(Failure::refused(
                "run_branch_not_moved",
                format!(
                    "Nobody else pushed to the branch of run {key}, so it goes on there as it is."
                ),
            ));
        }
        if *commit != pull.head {
            self.sees_others(record, pull)?;
            return Err(another_commit(record.progress.run.key(), pull));
        }
        record.goes_on_from(pull.head.clone());
        if let Some((target, _)) = record.in_a_pull() {
            pull.target = target.clone();
        }
        checkpoint(self.journal, record)
    }

    /// Whether all that the `pull` request shows is the run's: its work, or what the forge made of that and
    /// a base the pull request had.
    fn shows_its_own(
        &self,
        record: &Record,
        settings: &RunSettings,
        pull: &OpenPull,
    ) -> Result<bool, Failure> {
        let OpenPull { target, head, .. } = pull;
        if *head == target.head {
            return Ok(true);
        }
        let trees = self.looking(record, pull);
        let mut bases = vec![(settings.base.clone(), target.clone())];
        if pull.base != target.base {
            let base = trees.beside(&settings.base, &pull.base);
            let target = PublicationTarget {
                base: pull.base.clone(),
                ..target.clone()
            };
            bases.push((base.map_err(not_brought_back)?, target));
        }
        for (base, target) in &bases {
            let brought = pull.forge.base_merged_by(target, head);
            let Some(brought) = brought.map_err(publication::forge_failure)? else {
                continue;
            };
            let is_plain = trees.is_plain_merge(base, target, head, &brought);
            if is_plain.map_err(not_brought_back)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The trees of the run's checkout, for looks that make none.
    pub fn looking(&self, record: &Record, pull: &OpenPull) -> Trees {
        run_trees(record).with_budget(pull.deadline, Arc::clone(self.stop))
    }

    /// The trees of the run's checkout, once the run gave up the tree it was still to give up, has the one
    /// of the pool it is to work in, and holds its item again, to go on for this `aim`.
    pub async fn trees(
        &self,
        record: &mut Record,
        pull: &OpenPull,
        aim: &Aim,
    ) -> Result<Trees, Failure> {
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
        let again = aim.command(record.progress.run.key());
        let taken = passing::take_again(self.connection, self.journal, record, &again).await;
        if let Err(failure) = taken {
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
            lease.clear_for_a_run_without_copies(trees)?;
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

/// Refuses work that is not about the base of the `pull` request while others have given it another one, or
/// while that base holds the code of a fork to which the person of the run in `record` did not agree.
pub(super) fn keeps_its_base(
    record: &Record,
    pull: &OpenPull,
    journal: &Journal,
) -> Result<(), Failure> {
    if pull.base != pull.target.base {
        return Err(goes_elsewhere(record.progress.run.key(), pull));
    }
    may_take_its_base(record, journal)
}

/// Refuses a run that has spent one of its limits and cannot go on for this `aim` any more.
pub(super) fn within_its_limits(record: &Record, aim: &Aim) -> Result<(), Failure> {
    let instead = without_its_agent(record);
    match aim {
        Aim::GoOn => has_limits_left(record, "work on what you said", &instead),
        Aim::BringInBase => has_limits_left(record, "bring its base in", &instead),
        Aim::Publish => {
            let place = record.progress.run.workplace();
            let by_hand = place.map_or(instead, |place| by_hand(&place.branch));
            has_limits_left(record, "publish what it left", &by_hand)
        }
        Aim::Retarget { .. } => {
            has_limits_left(record, "take its pull request to another base", &instead)
        }
        Aim::GoOnFrom { .. } => {
            has_limits_left(record, "go on from the commits of others", &instead)
        }
    }
}

/// Refuses a run that has spent one of its limits, which cannot do `what` any more: its person can do what
/// `instead` says.
pub(super) fn has_limits_left(record: &Record, what: &str, instead: &str) -> Result<(), Failure> {
    let run = &record.progress.run;
    let Some(limit) = run.limit_before_agent() else {
        return Ok(());
    };
    let (key, spent) = (run.key(), spent(limit));
    Err(Failure::refused(
        "run_limit_spent",
        format!("Run {key} cannot {what}: {spent}. {instead}"),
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
    branch_at(checkout, branch).unwrap_or_else(|error| {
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
