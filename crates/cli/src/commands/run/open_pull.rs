//! The open pull request of a run that waits for its person, before anybody works on it here again: whether
//! it is still the run's to work on.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_run::PublicationTarget;
use yw_run_local::{CheckedPrStatus, GhForge, RunSettings, TreeError, Trees, branch_at};

use super::super::journal::Journal;
use super::super::journal::record::{KeptWork, Record, SeenApart};
use super::crew::{Crew, RunPrograms, Team};
use super::destination::GH;
use super::forges_merge::is_the_forges_merge;
use super::gone_back::apart;
use super::kept_back::KeptBack;
use super::layout::{checkout_of, run_trees};
use super::policy::{pin_policy, saved_settings};
use super::resume::Aim;
use super::reviewed::reconcile_review;
use super::saved::checkpoint;
use super::told_apart::{another_commit, others_pushed, to_go_on_from};
use super::{passing, publication};
use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};

/// The time that finding the pull request and bringing its branch back may take. A tree that is let
/// go of in between, and what cleans up after it, takes none of it.
pub(super) const TIME: Duration = Duration::from_secs(600);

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
    /// Until when this may take.
    pub deadline: Instant,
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
        let is_moved = goes.base != target.base;
        // The files are looked at again once it goes into its base.
        let before = Some(&record.apart).filter(|before| !(is_moved && before.without_files));
        let head = before.and_then(|_| record.head_apart());
        let now = SeenApart {
            base: is_moved.then(|| goes.base.clone()),
            without_files: before.is_some_and(|before| before.without_files),
            head: head.filter(|head| **head == observed.head).cloned(),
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
        let pipeline = record.progress.run.pipeline();
        let programs = RunPrograms::of(pipeline, &settings, &record.checkout, self.ctx)?;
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

    /// Writes down that the `pull` request shows what the run cannot go on from by itself.
    pub fn sees_others(&self, record: &mut Record, pull: &OpenPull) -> Result<(), Failure> {
        let now = SeenApart {
            head: Some(pull.head.clone()),
            without_files: false,
            base: record.apart.base.clone(),
        };
        self.sees(record, now)
    }

    /// Writes down what of the `pull` request keeps the run from the return that it is still to make.
    pub fn sees_kept(
        &self,
        record: &mut Record,
        pull: &OpenPull,
        kept: &KeptBack,
    ) -> Result<(), Failure> {
        let now = SeenApart {
            head: kept.is_of_the_commit().then(|| pull.head.clone()),
            without_files: kept.is_of_files(),
            base: record.apart.base.clone(),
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
            let now = SeenApart {
                base: record.apart.base.clone(),
                ..SeenApart::default()
            };
            return self.sees(record, now);
        }
        self.sees_others(record, pull)?;
        // It goes on from no commit of others before it went back.
        Err(if record.progress.run.going_back().is_some() {
            apart(record, self.journal)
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
        let OpenPull {
            target,
            head,
            base,
            forge,
            ..
        } = pull;
        if *head == target.head {
            return Ok(true);
        }
        let trees = self.looking(record, pull);
        is_the_forges_merge(&trees, forge, &settings.base, target, base, head)
    }

    /// The trees of the run's checkout, for looks that make none.
    pub fn looking(&self, record: &Record, pull: &OpenPull) -> Trees {
        run_trees(record).with_budget(pull.deadline, Arc::clone(self.stop))
    }
}

/// The work that the run left on its `branch`, when the branch still stands there.
pub(super) fn left_here(record: &Record, branch: &BranchName) -> Option<KeptWork> {
    let stands_at = stands_at(&record.checkout, branch);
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
