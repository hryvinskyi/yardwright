//! A run's work from its first agent to its pull request: the work of each state done once, and
//! what came of it handed to the run, whose rules say what comes next.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{fs, io};

use serde::{Deserialize, Serialize};

use yw_domain::commit::CommitSha;
use yw_domain::item::SendingKey;
use yw_run::{AgentProgram, AgentSession, ItemBrief, Report, Run, Spent, State, Step, Workplace};

use crate::checks::Checker;
use crate::item_files::ItemFiles;
use crate::launch::{Agents, Place};
use crate::metrics::{Stage, StageEvent, StageMetric, StageResult};
use crate::outputs::StageRecords;
use crate::publish::Publisher;
use crate::settings::{CheckCommand, RunSettings, ViewCommand};
use crate::trees::Trees;
use crate::views::{Pictures, ViewFiles};
use crate::words::{Words, next_words};

mod checking;
mod ends;
mod implementing;
mod named;
mod picturing;
mod preparing;
mod publishing;
mod reading;
mod records;
mod required;
mod reviewing;

use ends::{agent_commit, apply, limit, tree_failure};
pub use named::CaptionedView;
use named::known_views;
pub use records::opening_records;
use records::{records_of, step_place};
use required::RequiredChecks;
pub use required::before_publication;

/// The file yw's hooks leave in a run's records once they ran for it: a program that skips them
/// says nothing of it, so a run looks for the sign.
pub const HOOKS_SEEN: &str = "hooks-seen";

/// A run, and what its work needs that the run's rules do not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    /// The run.
    pub run: Run,
    /// The implementer's session, which every fix round goes on with.
    pub session: Option<AgentSession>,
    /// The line it last named the whole change by.
    #[serde(default)]
    pub title: String,
    /// Why it last said the change is made; empty when that answer gave no reason.
    #[serde(default)]
    pub why: String,
    /// What it last said a person who uses the project gets; empty when that answer named nothing.
    #[serde(default)]
    pub changes: Vec<String>,
    /// What the implementer last said the change does.
    pub summary: String,
    /// The choices it said it made where the item left one open.
    #[serde(default)]
    pub assumptions: Vec<String>,
    /// What it last said to those who run the work, which no reader of the repository is shown.
    #[serde(default)]
    pub reply: String,
    /// How many of its closing answers were taken, each with a reply of its own. A reply can repeat the
    /// words of the one before.
    #[serde(default)]
    pub replies: u32,
    /// Whether the implementer was given the repository's template for pull requests, which it fills
    /// with its summary; `None` in a journal from before that was written down, and until the first
    /// round.
    #[serde(default)]
    pub by_template: Option<bool>,
    /// The pictures taken of the views before the work and after it.
    #[serde(default, skip_serializing_if = "Pictures::is_empty")]
    pub pictures: Pictures,
    /// The views it last said show the change, of those that the settings have: each once, in its
    /// order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<CaptionedView>,
    /// Why it last said there is nothing to see of the change; empty beside a view.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub no_views: String,
}

impl Progress {
    /// Takes what `report` says to those who run the work, whatever becomes of the rest of it.
    fn hear(&mut self, report: &Report) {
        self.reply.clone_from(&report.reply);
        self.replies = self.replies.saturating_add(1);
    }

    /// Takes over how `report` tells the whole change, in place of all an earlier one told of it. Of
    /// the views it names those count that are among `known`, and why there is nothing to see only
    /// when none is left and there was one to name.
    fn tell(&mut self, report: Report, known: &[ViewCommand]) {
        self.title = report.title;
        self.why = report.why;
        self.changes = report.changes;
        self.summary = report.summary;
        self.assumptions = report.assumptions;
        self.views = known_views(report.views, known);
        self.no_views = if self.views.is_empty() && !known.is_empty() {
            report.no_views
        } else {
            String::new()
        };
    }
}

/// What does a run's work.
pub struct Rounds<'a> {
    /// Starts the agents.
    pub agents: &'a Agents<'a>,
    /// Runs the checks.
    pub checker: &'a Checker<'a>,
    /// Commits and compares the tree.
    pub trees: &'a Trees,
    /// Publishes the approved work.
    pub publisher: &'a Publisher<'a>,
    /// The program that implements.
    pub implementer: &'a dyn AgentProgram,
    /// The program that reviews.
    pub reviewer: &'a dyn AgentProgram,
    /// How runs work in the repository.
    pub settings: &'a RunSettings,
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
        [
            &place.tree,
            self.trees.checkout(),
            files.configured(),
            views.configured(),
            self.records,
            self.home,
        ]
        .into_iter()
        .flat_map(|directory| [Some(directory.to_owned()), fs::canonicalize(directory).ok()])
        .flatten()
        .map(|directory| directory.to_string_lossy().into_owned())
        .collect()
    }

    /// Does the run's work until it waits for a person, is held up or ends. Checkpoints record each stage's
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
            } else if let Some(said) = next_words(self.words, &progress.run) {
                // Asking takes a while. Stopped meanwhile, the run leaves the words where they wait.
                if self.stop.load(Ordering::Relaxed) {
                    continue;
                }
                let key = said.key.clone();
                progress.run = apply(&progress.run, Step::Told(said), Spent::default());
                checkpoint(&progress, None)?;
                self.words.written_down(&key);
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
                if let State::Implementing(_) = progress.run.state()
                    && let Some(place) = progress.run.workplace()
                {
                    match self.trees.head(place) {
                        Ok(head)
                            if progress.run.agent_head().is_none_or(|saved| *saved == head) =>
                        {
                            progress.run.record_agent_head(head);
                        }
                        Ok(_) => {
                            progress.run = apply(&progress.run, agent_commit(), Spent::default());
                            checkpoint(&progress, None)?;
                            break;
                        }
                        Err(error) => {
                            progress.run =
                                apply(&progress.run, tree_failure(error), Spent::default());
                            checkpoint(&progress, None)?;
                            break;
                        }
                    }
                }
                let Some(stage) = Stage::of(progress.run.state()) else {
                    break;
                };
                let mut metric = StageMetric::started(
                    stage,
                    progress.run.fixes(),
                    match stage {
                        Stage::Implementing => Some(&self.settings.implementer_profile),
                        Stage::Reviewing => Some(&self.settings.reviewer_profile),
                        _ => None,
                    },
                );
                if progress.run.state().is_an_agents() {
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
                && checks.all().iter().map(|check| &check.name).eq(self
                    .settings
                    .checks
                    .iter()
                    .map(|command| &command.name))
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
            State::Preparing => self.prepare(&place, &progress.run, issues.unwrap_or_default()),
            State::Implementing(assignment) if progress.run.answers_in_words() => {
                self.answer(item, assignment, &place, &mut progress, metric)
            }
            State::Implementing(assignment) => {
                self.implement(item, assignment, &place, &mut progress, issues, metric)
            }
            State::Checking | State::Rechecking => {
                self.check(&place, &progress.run, &mut checked_head)
            }
            State::Reviewing => self.review(item, &place, &progress, metric),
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
        let result = StageResult::step(&step);
        let heard = match &step {
            Step::Explained { said, .. } => said.as_ref().map(|said| said.key.clone()),
            _ => None,
        };
        progress.run.mark_agent_returned();
        progress.run = apply(&progress.run, step, spent);
        if let Some(head) = checked_head {
            progress.run.record_checked_head(head);
        }
        let result = StageResult::ended(&progress.run).unwrap_or(result);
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
