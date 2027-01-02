//! The pictures of a round: how the views look before the first work, and at each commit that the last
//! work came to.

use std::io;
use std::time::{Duration, Instant};

use yw_domain::commit::CommitSha;
use yw_run::{Run, Spent, Step};

use super::ends::{broken, check_failure, elapsed, time_left_after};
use super::{Landed, Progress, Rounds};
use crate::checks::CheckedOutcome;
use crate::outputs::StageRecords;
use crate::views::{Photographed, Photographer, Side, ViewFiles, WantedPicture};

/// The side that a run shows once its stage ended with `step`, and the commit its tree is at; none when
/// that stage shows nothing. A tree made ready again for an open pull request, or where a return `landed`,
/// holds work already, and only what passed the required checks, at the commit `proven`, is worth a look.
fn shown_by(
    step: &Step,
    run: &Run,
    landed: Option<&Landed>,
    proven: Option<&CommitSha>,
) -> Option<(Side, CommitSha)> {
    match step {
        Step::Prepared(place) if run.published().is_none() && run.may_work() => {
            let start = place.start();
            let is_at_the_start = landed.is_none_or(|landed| landed.commit == *start);
            is_at_the_start.then(|| (Side::Before, start.clone()))
        }
        Step::Checked(checks) if checks.passed() && run.judges_last_work() => {
            proven.map(|commit| (Side::After, commit.clone()))
        }
        Step::Assigned(_)
        | Step::AssignedIn { .. }
        | Step::Prepared(_)
        | Step::Implemented
        | Step::Explained { .. }
        | Step::LeftAsItWas
        | Step::CutOff
        | Step::Asked(_)
        | Step::Answered(_)
        | Step::Told(_)
        | Step::TakenUp(_)
        | Step::LookOver(_)
        | Step::GoesBack(_)
        | Step::WentBack { .. }
        | Step::BroughtIn
        | Step::Conflicts(_)
        | Step::Checked(_)
        | Step::NothingToCheck
        | Step::Reviewed(_)
        | Step::Recheck
        | Step::Rebased(_)
        | Step::Published(_)
        | Step::AwaitsCi
        | Step::Unanswered
        | Step::Merged
        | Step::Closed
        | Step::HeldUp(_)
        | Step::Failed(_)
        | Step::Stopped => None,
    }
}

impl Rounds<'_> {
    /// How the stage ends that ended with `step` and took `spent`, once the pictures are taken that
    /// belong to it. Each is saved with `progress` before the next one begins, so one that is there is
    /// never taken twice.
    ///
    /// # Errors
    /// The run could not be saved.
    pub(super) fn with_pictures(
        &self,
        step: Step,
        spent: Spent,
        proven: Option<&CommitSha>,
        progress: &mut Progress,
        save: &mut dyn FnMut(&Progress) -> io::Result<()>,
    ) -> io::Result<(Step, Spent)> {
        let landed = progress.landed.as_ref();
        let Some((side, commit)) = shown_by(&step, &progress.run, landed, proven) else {
            return Ok((step, spent));
        };
        if self.settings.views.is_empty() {
            return Ok((step, spent));
        }
        let records = match self.records_of(&progress.run) {
            Ok(records) => records,
            Err(why) => return Ok((broken(why), spent)),
        };
        let started = Instant::now();
        let time = self.trees.time_left(time_left_after(&progress.run, spent));
        let left = || time.saturating_sub(started.elapsed());
        let mut step = step;
        for view in &self.settings.views {
            if progress.pictures.has(&view.name, side, &commit) {
                continue;
            }
            let commit = &commit;
            let wanted = WantedPicture { view, side, commit };
            let missed = match self.take(wanted, progress, &records, left) {
                Ok(missed) => missed,
                Err(ended) => {
                    step = check_failure(ended);
                    break;
                }
            };
            save(progress)?;
            if let Some(why) = missed {
                step = Step::HeldUp(why);
                break;
            }
        }
        let spent = spent.plus(Spent::time(elapsed(started.elapsed())));
        Ok((step, spent))
    }

    /// Takes one picture and has `progress` know what came of it. Answers why the run cannot go on
    /// without it, when it is needed and there is none.
    fn take(
        &self,
        wanted: WantedPicture<'_>,
        progress: &mut Progress,
        records: &StageRecords,
        left: impl Fn() -> Duration,
    ) -> Result<Option<String>, CheckedOutcome> {
        let WantedPicture { view, side, commit } = wanted;
        let Some(place) = progress.run.workplace() else {
            return Ok(None);
        };
        let taken = Photographer::new(self.checker.commands(), self.checker.waits()).take(
            wanted,
            self.place(&progress.run, place, records),
            left,
            || self.trees.require_at(place, commit),
        )?;
        let files = ViewFiles::beside(self.records);
        let not_kept = |error| {
            CheckedOutcome::NotRun(format!(
                "The picture of the view '{}' could not be kept: {error}",
                view.name
            ))
        };
        match taken {
            Photographed::Picture(picture, content) => {
                files.put(&view.name, side, &content).map_err(not_kept)?;
                progress.pictures.keep(&view.name, side, picture);
                Ok(None)
            }
            Photographed::Nothing { why, printed } => {
                // One of an earlier commit would pass for one of this.
                files.take_out(&view.name, side).map_err(not_kept)?;
                progress.pictures.miss(&view.name, side, why, commit);
                Ok(wanted.is_needed().then(|| {
                    let printed = printed.map_or_else(String::new, |printed| {
                        format!(" What it printed is in {}", printed.display())
                    });
                    format!(
                        "The view '{}' has to be seen after the work, and there is no picture of it. \
                         {why}{printed}",
                        view.name
                    )
                }))
            }
        }
    }
}
