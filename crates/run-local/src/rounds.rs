//! A run's work from its first agent to its pull request: the work of each state done once, and
//! what came of it handed to the run, whose rules say what comes next.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{fs, io};

use yw_domain::commit::CommitSha;
use yw_domain::item::SendingKey;
use yw_run::{BackRequest, ItemBrief, Run, Spent, State, Step, Workplace};

use crate::checks::Checker;
use crate::extensions::Extensions;
use crate::item_files::ItemFiles;
use crate::launch::{Agent, Agents, Place};
use crate::metrics::{Stage, StageEvent, StageMetric, StageResult};
use crate::outputs::StageRecords;
use crate::publish::Publisher;
use crate::settings::{CheckCommand, ProjectCheck, RunSettings};
use crate::trees::Trees;
use crate::views::ViewFiles;
use crate::word_pictures::WordPictureFiles;
use crate::words::Words;

mod beside;
mod checking;
mod ends;
mod going_back;
mod implementing;
mod named;
mod picturing;
mod preparing;
mod progress;
mod publishing;
mod reading;
mod records;
mod required;
mod reviewing;
mod sessions;
mod there;
mod turning;

use ends::{agent_commit, apply, limit, tree_failure};
use going_back::WentOn;
pub use going_back::{Landed, led_by_another};
pub use named::CaptionedView;
pub use progress::Progress;
pub use records::{cleaning_records, opening_records};
use records::{records_of, step_place};
use required::RequiredChecks;
pub use required::before_publication;
pub use sessions::{Worker, goes_on_in, wishes_done};
pub use there::PullSaid;

/// The file yw's hooks leave in a run's records once they ran for it: a program that skips them
/// says nothing of it, so a run looks for the sign.
pub const HOOKS_SEEN: &str = "hooks-seen";

/// What does a run's work.
pub struct Rounds<'a> {
    /// Starts the agents.
    pub agents: &'a Agents<'a>,
    /// Runs the checks.
    pub checker: &'a Checker<'a>,
    /// Commits and compares the tree.
    pub trees: &'a Trees,
    /// Publishes the approved work; none for a run whose pipeline has no work.
    pub publisher: Option<&'a Publisher<'a>>,
    /// Who does the work, and answers in words.
    pub implementer: Agent<'a>,
    /// Who reviews it.
    pub reviewer: Agent<'a>,
    /// How runs work in the repository.
    pub settings: &'a RunSettings,
    /// The programs that are plugged in for the checks of those settings.
    pub extensions: &'a Extensions,
    /// What the project is called, which such a program is told.
    pub project: &'a str,
    /// The directory each piece of work keeps what it read and printed in, outside the tree. yw's
    /// hooks leave [`HOOKS_SEEN`] in it once they ran for the run.
    pub records: &'a Path,
    /// Raised when a person stops the run; the agents and the checks are given it too.
    pub stop: &'a AtomicBool,
    /// What the person who runs it says meanwhile, asked for before each piece of work and before a run
    /// leaves a step that answers.
    pub words: &'a dyn Words,
    /// The commit that work on the run's open pull request began at: what that shows, or what the run
    /// had left on top of it.
    pub began_at: Option<&'a CommitSha>,
    /// The commit that the run's open pull request held when the work began.
    pub shown: Option<&'a CommitSha>,
    /// The pull request that the run began from, where there is one.
    pub pull_there: Option<PullSaid<'a>>,
    /// The home directory of the person who runs it.
    pub home: &'a Path,
}

impl Rounds<'_> {
    /// The directories of this machine that no text for others names, while the run works at `place`:
    /// those its agents work in or are given, and the home directory. Each is spelled as it is
    /// configured and, where it is there, as the system resolves it: an agent may cite either.
    pub fn private_directories(&self, place: &Workplace) -> Vec<String> {
        let files = ItemFiles::beside(self.records);
        let views = ViewFiles::beside(self.records);
        let word_pictures = WordPictureFiles::beside(self.records);
        [
            &place.tree,
            self.trees.checkout(),
            files.configured(),
            views.configured(),
            word_pictures.configured(),
            self.records,
            self.home,
        ]
        .into_iter()
        .flat_map(|directory| [Some(directory.to_owned()), fs::canonicalize(directory).ok()])
        .flatten()
        .map(|directory| directory.to_string_lossy().into_owned())
        .collect()
    }

    /// Does the run's work until it waits for a person, is held up or ends, or until its next work is that
    /// of other agents, which its person chose ([`Run::awaits_agents`]). Checkpoints record each stage's
    /// outcome and the intent to launch an agent under a token cap.
    ///
    /// # Errors
    /// A checkpoint could not be saved. No further work happens.
    pub fn work(
        &self,
        item: &ItemBrief<'_>,
        progress: Progress,
        checkpoint: &mut dyn FnMut(&Progress) -> io::Result<()>,
    ) -> io::Result<Progress> {
        self.drive(item, progress, None, &mut |progress, _| {
            checkpoint(progress)
        })
    }

    /// Runs every stage up to publication, leaving external mutations to the journal owner.
    ///
    /// # Errors
    /// A checkpoint could not be saved.
    pub fn work_for_publication(
        &self,
        item: &ItemBrief<'_>,
        progress: Progress,
        issues: &[u64],
        checkpoint: &mut dyn FnMut(&Progress, Option<StageEvent>) -> io::Result<()>,
    ) -> io::Result<Progress> {
        self.drive(item, progress, Some(issues), checkpoint)
    }

    fn drive(
        &self,
        item: &ItemBrief<'_>,
        mut progress: Progress,
        issues: Option<&[u64]>,
        checkpoint: &mut dyn FnMut(&Progress, Option<StageEvent>) -> io::Result<()>,
    ) -> io::Result<Progress> {
        while progress.run.goes_on() && progress.run.workplace().is_some() {
            // A tree that is half on its way back is no work: nothing else is done with it, not even a stop.
            if progress.run.going_back().is_some() {
                let mut save = |progress: &Progress| checkpoint(progress, None);
                match self.goes_back(&mut progress, &mut save)? {
                    WentOn::Here => continue,
                    WentOn::WithAnother => break,
                }
            }
            progress = if self.stop.load(Ordering::Relaxed) {
                Progress {
                    run: apply(&progress.run, Step::Stopped, Spent::default()),
                    ..progress
                }
            } else if let Some(reached) = progress.run.limit_before_work() {
                Progress {
                    run: apply(&progress.run, limit(reached), Spent::default()),
                    ..progress
                }
            } else if self.hears_words(&mut progress, issues, &mut |progress| {
                checkpoint(progress, None)
            })? {
                continue;
            } else if let Some(step) = self.refresh_evidence(&progress.run) {
                Progress {
                    run: apply(&progress.run, step, Spent::default()),
                    ..progress
                }
            } else {
                if issues.is_some() && *progress.run.state() == State::Publishing {
                    break;
                }
                if progress.run.awaits_agents().is_some() {
                    break;
                }
                if let Some(ended) = self.note_where_an_agent_begins(&mut progress.run) {
                    progress.run = apply(&progress.run, ended, Spent::default());
                    checkpoint(&progress, None)?;
                    break;
                }
                let Some(stage) = Stage::of(progress.run.state()) else {
                    break;
                };
                let mut metric = StageMetric::started(
                    stage,
                    progress.run.fixes(),
                    match stage {
                        Stage::Implementing => Some((
                            self.implementer.program.name(),
                            &self.settings.implementer_profile,
                        )),
                        // A review that is done already is nobody's work now.
                        Stage::Reviewing => progress.run.begins_an_agent().then(|| {
                            (
                                self.reviewer.program.name(),
                                &self.settings.reviewer_profile,
                            )
                        }),
                        Stage::Workspace
                        | Stage::Preparing
                        | Stage::Checking
                        | Stage::Rechecking
                        | Stage::BeforePush
                        | Stage::Publishing
                        | Stage::Ci
                        | Stage::Rescuing
                        | Stage::Cleanup => None,
                    },
                );
                self.begin_session(&mut progress);
                if progress.run.begins_an_agent() {
                    progress.run.mark_agent_in_flight();
                }
                if issues.is_some() {
                    checkpoint(&progress, Some(StageEvent::Started(metric.clone())))?;
                } else if progress.run.state().is_an_agents() {
                    checkpoint(&progress, None)?;
                }
                let started = std::time::Instant::now();
                let (next, result, heard) =
                    self.step(item, progress, issues, &mut metric, &mut |progress| {
                        checkpoint(progress, None)
                    })?;
                let metric = metric.finished(started.elapsed(), result);
                progress = next;
                checkpoint(&progress, Some(StageEvent::Finished(metric)))?;
                if let Some(key) = heard {
                    self.words.written_down(&key);
                }
                continue;
            };
            checkpoint(&progress, None)?;
        }
        Ok(progress)
    }

    /// Has the `run` remember the commit its next agent finds the tree at. A reviewer that a process left at
    /// its work may have changed the tree: that is undone for the next one, which looks at the same work. The
    /// step that ends the run when the tree cannot be begun in.
    fn note_where_an_agent_begins(&self, run: &mut Run) -> Option<Step> {
        let place = run.workplace()?.clone();
        let head = match run.state() {
            State::Implementing(_) => match self.trees.head(&place) {
                Ok(head) if run.agent_head().is_none_or(|saved| *saved == head) => Ok(head),
                Ok(_) => return Some(agent_commit()),
                Err(error) => Err(error),
            },
            State::LookingOver => match run.agent_head().cloned() {
                Some(head) => self.trees.leave_as_found(&place, &head).map(|()| head),
                None => self.trees.clean_head(&place),
            },
            State::Preparing
            | State::Checking
            | State::Reviewing
            | State::Publishing
            | State::Rechecking
            | State::WaitingForAnswer(_)
            | State::WaitingForCi(_)
            | State::WaitingForPerson(_)
            | State::Merged(_)
            | State::Rejected(_)
            | State::Answered
            | State::Failed(_)
            | State::Stopped => return None,
        };
        match head {
            Ok(head) => {
                run.record_agent_head(head);
                None
            }
            Err(error) => Some(tree_failure(error)),
        }
    }

    /// Has the run hear what its person said since, and `save` it with that, or with which words wait on.
    /// Whether the run is another after that: what it does next may be other work then, or none.
    fn hears_words(
        &self,
        progress: &mut Progress,
        issues: Option<&[u64]>,
        save: &mut dyn FnMut(&Progress) -> io::Result<()>,
    ) -> io::Result<bool> {
        let before = progress.sessions.clone();
        let Some(said) = progress.next_words(self.words) else {
            if progress.sessions != before {
                save(progress)?;
            }
            return Ok(false);
        };
        // Asking takes a while. Stopped meanwhile, the run leaves the words where they wait.
        if self.stop.load(Ordering::Relaxed) {
            return Ok(true);
        }
        let key = said.key.clone();
        if let Ok(request) = BackRequest::try_from(said.clone()) {
            let issues = issues.unwrap_or_default();
            if !self.is_to_go_back(progress, request, issues, save)? {
                if progress.sessions != before {
                    save(progress)?;
                }
                return Ok(false);
            }
        } else {
            progress.run = apply(&progress.run, Step::Told(said), Spent::default());
            save(progress)?;
        }
        // What the run could not take, as when its work failed over it, waits where it is.
        if progress.run.knows(&key) {
            self.words.written_down(&key);
        }
        Ok(true)
    }

    fn refresh_evidence(&self, run: &Run) -> Option<Step> {
        if !run.stands_on_proven_work() {
            return None;
        }
        let place = run.workplace()?;
        match self.trees.clean_head(place) {
            Ok(head) if run.checked_head() == Some(&head) && self.has_required_checks(run) => None,
            Ok(_) => Some(Step::Recheck),
            Err(error) => Some(tree_failure(error)),
        }
    }

    fn has_required_checks(&self, run: &Run) -> bool {
        run.checks().is_some_and(|checks| {
            checks.passed()
                && checks.all().iter().map(|check| check.name.as_str()).eq(self
                    .settings
                    .checks
                    .iter()
                    .map(ProjectCheck::name))
        })
    }

    /// Does the work of the run's state once. Answers the run after it, how the work ended, and the key
    /// of what its person said that the run holds since, to be let go of once the run is saved. `save`
    /// writes down what was learned meanwhile and holds whatever becomes of the rest of the work.
    fn step(
        &self,
        item: &ItemBrief<'_>,
        mut progress: Progress,
        issues: Option<&[u64]>,
        metric: &mut StageMetric,
        save: &mut dyn FnMut(&Progress) -> io::Result<()>,
    ) -> io::Result<(Progress, StageResult, Option<SendingKey>)> {
        let Some(place) = progress.run.workplace().cloned() else {
            return Ok((progress, StageResult::Failed, None));
        };
        let mut checked_head = None;
        let (step, spent) = match progress.run.state().clone() {
            State::Preparing => self.prepare(&place, &progress, issues.unwrap_or_default()),
            State::Implementing(assignment) if progress.run.answers_in_words() => {
                self.answer(item, assignment, &place, &mut progress, metric)
            }
            State::Implementing(assignment) => {
                let (step, spent) =
                    self.implement(item, assignment, &place, &mut progress, issues, metric);
                (self.ends_what_shows_copies(step, &place), spent)
            }
            State::Checking | State::Rechecking => {
                self.check(&place, &mut progress, &mut checked_head)
            }
            State::Reviewing => self.review(item, &place, &mut progress, metric, save)?,
            State::LookingOver => self.look_over(item, &place, &mut progress, metric, save)?,
            State::Publishing => self.publish(item, &place, &progress),
            State::WaitingForAnswer(_)
            | State::WaitingForCi(_)
            | State::WaitingForPerson(_)
            | State::Merged(_)
            | State::Rejected(_)
            | State::Answered
            | State::Failed(_)
            | State::Stopped => return Ok((progress, StageResult::Failed, None)),
        };
        let (step, spent) =
            self.with_pictures(step, spent, checked_head.as_ref(), &mut progress, save)?;
        let result = if progress.run.is_left_unanswered_by(&step) {
            StageResult::AgentFailed
        } else {
            StageResult::step(&step)
        };
        let heard = match &step {
            Step::Explained { said, .. } => said.as_ref().map(|said| said.key.clone()),
            Step::Assigned(_)
            | Step::AssignedIn { .. }
            | Step::Prepared(_)
            | Step::Implemented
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
        };
        let from = progress.run.agent_head().cloned();
        progress.run.mark_agent_returned();
        let next = match progress.run.state() {
            State::Implementing(_) => self.after_its_agent(&place, &progress, from, step, spent),
            State::Preparing
            | State::Checking
            | State::Reviewing
            | State::Publishing
            | State::Rechecking
            | State::LookingOver
            | State::WaitingForAnswer(_)
            | State::WaitingForCi(_)
            | State::WaitingForPerson(_)
            | State::Merged(_)
            | State::Rejected(_)
            | State::Answered
            | State::Failed(_)
            | State::Stopped => apply(&progress.run, step, spent),
        };
        let before = std::mem::replace(&mut progress.run, next);
        if let Some(head) = checked_head {
            progress.run.record_checked_head(head);
        }
        let result = StageResult::of_stage(&before, &progress.run, result);
        let heard = heard.filter(|key| progress.run.knows(key));
        Ok((progress, result, heard))
    }

    fn required(
        &self,
        commands: &[CheckCommand],
        place: &Workplace,
        run: &Run,
        head: &CommitSha,
        evidence_head: Option<&CommitSha>,
        stage: &str,
    ) -> (Option<Step>, Spent) {
        RequiredChecks {
            checker: self.checker,
            trees: self.trees,
            records: self.records,
        }
        .run(commands, place, run, head, evidence_head, stage)
    }

    fn records_of(&self, run: &Run) -> Result<StageRecords, String> {
        records_of(self.records, run)
    }

    fn place<'p>(
        &self,
        run: &'p Run,
        place: &'p Workplace,
        records: &'p StageRecords,
    ) -> Place<'p> {
        step_place(run, place, records)
    }
}
