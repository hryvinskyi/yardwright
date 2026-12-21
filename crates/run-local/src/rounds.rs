//! A run's work from its first agent to its pull request: the work of each state done once, and
//! what came of it handed to the run, whose rules say what comes next.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use yw_run::{
    AgentProgram, AgentSession, Assignment, Failure, ItemBrief, Limit, Order, Report, Run, Said,
    Spent, State, Step, Work, Workplace, implementer_prompt, pull_request_text, reviewer_prompt,
};

use crate::checks::{CheckedOutcome, Checker};
use crate::launch::{Agents, Outcome, Place};
use crate::publish::{Publication, Publisher};
use crate::settings::RunSettings;
use crate::trees::Trees;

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
    /// What the implementer last said it did.
    pub summary: String,
    /// The choices it said it made where the item left one open.
    #[serde(default)]
    pub assumptions: Vec<String>,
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
}

impl Rounds<'_> {
    /// Does the run's work until it waits for a person or ends, handing the run to `after_each`
    /// after each piece of work. A run that is still being prepared is answered as it is.
    pub fn work(
        &self,
        item: &ItemBrief<'_>,
        mut progress: Progress,
        after_each: &mut dyn FnMut(&Progress),
    ) -> Progress {
        while progress.run.state().is_working() && *progress.run.state() != State::Preparing {
            progress = if self.stop.load(Ordering::Relaxed) {
                Progress {
                    run: apply(&progress.run, Step::Stopped, Spent::default()),
                    ..progress
                }
            } else {
                self.step(item, progress)
            };
            after_each(&progress);
        }
        progress
    }

    /// Does the work of the run's state once.
    pub fn step(&self, item: &ItemBrief<'_>, mut progress: Progress) -> Progress {
        let Some(place) = progress.run.workplace().cloned() else {
            return progress;
        };
        let (step, spent) = match progress.run.state().clone() {
            State::Implementing(assignment) => {
                self.implement(item, assignment, &place, &mut progress)
            }
            State::Checking | State::Rechecking => self.check(&place, &progress.run),
            State::Reviewing => self.review(item, &place, &progress.run),
            State::Publishing => self.publish(item, &place, &progress),
            _ => return progress,
        };
        progress.run = apply(&progress.run, step, spent);
        progress
    }

    /// The agent's work on `assignment`, committed.
    fn implement(
        &self,
        item: &ItemBrief<'_>,
        assignment: Assignment,
        place: &Workplace,
        progress: &mut Progress,
    ) -> (Step, Spent) {
        let run = &progress.run;
        let commands: Vec<String> = self
            .settings
            .checks
            .iter()
            .map(|check| check.command.clone())
            .chain(self.settings.commands.iter().cloned())
            .collect();
        let prompt = implementer_prompt(
            item,
            assignment,
            &commands,
            run.checks(),
            run.review(),
            run.exchange(),
        );
        let order = Order {
            prompt: &prompt,
            work: Work::Implement {
                session: progress.session.as_ref(),
                commands: &commands,
            },
            budget: run.limits().budget_left(run.spent()),
        };
        let launched = match self.records_of(run) {
            Ok(records) => self.agents.launch(
                self.implementer,
                &order,
                self.place(run, place, &records),
                time_left(run),
            ),
            Err(why) => return (broken(why), Spent::default()),
        };
        let took = elapsed(launched.took);
        let answer = match launched.outcome {
            Outcome::Answered(answer) => answer,
            Outcome::OutOfTime => return (limit(Limit::Time), Spent::time(took)),
            Outcome::Stopped => return (Step::Stopped, Spent::time(took)),
            Outcome::NotRun(why) => return (broken(why), Spent::time(took)),
        };
        let spent = Spent::agent(took, answer.cost);
        if let Some(session) = answer.session {
            progress.session = Some(session);
        }
        let step = match answer.said {
            Said::Done(_) if !self.records.join(HOOKS_SEEN).exists() => broken(format!(
                "{} worked without yw's hooks, so nothing kept it out of the areas others hold. {}",
                self.implementer.name(),
                self.implementer.without_hooks()
            )),
            Said::Done(report) => {
                let message = match assignment {
                    Assignment::Item | Assignment::Answers => item.title.trim().to_owned(),
                    Assignment::FailedChecks => "Fix what the checks found".to_owned(),
                    Assignment::Findings => "Fix what the review found".to_owned(),
                };
                match self.trees.commit(&place.tree, &message) {
                    Ok(_) => {
                        progress.summary = report.summary;
                        progress.assumptions = report.assumptions;
                        Step::Implemented
                    }
                    Err(error) => broken(error.to_string()),
                }
            }
            Said::Asked(questions) => Step::Asked(questions),
            Said::OutOfBudget => limit(Limit::Budget),
            Said::Reviewed(_) => broken(format!(
                "{} answered with a review where it was asked for work",
                self.implementer.name()
            )),
            Said::Broken(why) => broken(why),
        };
        (step, spent)
    }

    /// The project's checks on the work.
    fn check(&self, place: &Workplace, run: &Run) -> (Step, Spent) {
        let records = match self.records_of(run) {
            Ok(records) => records,
            Err(why) => return (broken(why), Spent::default()),
        };
        let checked = self.checker.run(
            &self.settings.checks,
            self.place(run, place, &records),
            time_left(run),
        );
        let spent = Spent::time(elapsed(checked.took));
        let step = match checked.outcome {
            CheckedOutcome::Ran(checks) => Step::Checked(checks),
            CheckedOutcome::OutOfTime => limit(Limit::Time),
            CheckedOutcome::Stopped => Step::Stopped,
            CheckedOutcome::NotRun(why) => broken(why),
        };
        (step, spent)
    }

    /// Another agent's review of the work, which must leave the tree as it found it.
    fn review(&self, item: &ItemBrief<'_>, place: &Workplace, run: &Run) -> (Step, Spent) {
        let Some(checks) = run.checks() else {
            return (
                broken("there are no checks to review by".to_owned()),
                Spent::default(),
            );
        };
        let prepared = self.records_of(run).and_then(|records| {
            let at = self
                .trees
                .commit(&place.tree, "Work before its review")
                .map_err(|error| error.to_string())?;
            let diff = self
                .trees
                .diff(&place.tree, &place.base)
                .map_err(|error| error.to_string())?;
            Ok((records, at, diff))
        });
        let (records, at, diff) = match prepared {
            Ok(prepared) => prepared,
            Err(why) => return (broken(why), Spent::default()),
        };
        let prompt = reviewer_prompt(item, &diff, checks);
        let order = Order {
            prompt: &prompt,
            work: Work::Review,
            budget: run.limits().budget_left(run.spent()),
        };
        let launched = self.agents.launch(
            self.reviewer,
            &order,
            self.place(run, place, &records),
            time_left(run),
        );
        let took = elapsed(launched.took);
        match self.trees.is_at(&place.tree, &at) {
            Ok(true) => {}
            Ok(false) => {
                let step = match self.trees.restore(&place.tree, &at) {
                    Ok(()) => Step::Failed(Failure::ReviewerChangedTheWork),
                    Err(error) => broken(format!(
                        "the reviewer changed the work, and it could not be taken back: {error}"
                    )),
                };
                return (step, Spent::time(took));
            }
            Err(error) => return (broken(error.to_string()), Spent::time(took)),
        }
        let answer = match launched.outcome {
            Outcome::Answered(answer) => answer,
            Outcome::OutOfTime => return (limit(Limit::Time), Spent::time(took)),
            Outcome::Stopped => return (Step::Stopped, Spent::time(took)),
            Outcome::NotRun(why) => return (broken(why), Spent::time(took)),
        };
        let step = match answer.said {
            Said::Reviewed(review) => Step::Reviewed(review),
            Said::OutOfBudget => limit(Limit::Budget),
            Said::Done(_) | Said::Asked(_) => broken(format!(
                "{} ended its review without a verdict",
                self.reviewer.name()
            )),
            Said::Broken(why) => broken(why),
        };
        (step, Spent::agent(took, answer.cost))
    }

    /// The approved work published.
    fn publish(
        &self,
        item: &ItemBrief<'_>,
        place: &Workplace,
        progress: &Progress,
    ) -> (Step, Spent) {
        let run = &progress.run;
        let (Some(checks), Some(review)) = (run.checks(), run.review()) else {
            return (
                broken("there is no checked and approved work to publish".to_owned()),
                Spent::default(),
            );
        };
        let report = Report {
            summary: progress.summary.clone(),
            assumptions: progress.assumptions.clone(),
        };
        let (title, body) = pull_request_text(item.id, item.title, &report, checks, review);
        let started = std::time::Instant::now();
        let step = match self
            .publisher
            .publish(place, &self.settings.base, &title, &body)
        {
            Ok(Publication::Rebased(onto)) => Step::Rebased(onto),
            Ok(Publication::Opened(pull_request)) => Step::Published(pull_request),
            Err(error) => broken(error.to_string()),
        };
        (step, Spent::time(elapsed(started.elapsed())))
    }

    /// Where the work of the run's state keeps its records: a directory of its own for each state
    /// and fix round.
    fn records_of(&self, run: &Run) -> Result<PathBuf, String> {
        let mut name = format!("{}-{}", run.fixes(), run.state().name());
        if run.asked() > 0 {
            let _ = write!(name, "-after-{}-answers", run.asked());
        }
        let records = self.records.join(name);
        fs::create_dir_all(&records)
            .map_err(|error| format!("{} could not be made: {error}", records.display()))?;
        Ok(records)
    }

    fn place<'p>(&self, run: &'p Run, place: &'p Workplace, records: &'p Path) -> Place<'p> {
        Place {
            run: run.key(),
            tree: &place.tree,
            records,
        }
    }
}

/// The run after `step`. A step its state cannot take, which this module never makes, ends it.
fn apply(run: &Run, step: Step, spent: Spent) -> Run {
    match run.after(step, spent) {
        Ok(next) => next,
        Err(refused) => run
            .after(Step::Failed(Failure::Broken(refused.to_string())), spent)
            .unwrap_or_else(|_| run.clone()),
    }
}

fn broken(why: String) -> Step {
    Step::Failed(Failure::Broken(why))
}

fn limit(limit: Limit) -> Step {
    Step::Failed(Failure::Limit(limit))
}

/// The time the run has left, as a process is given it.
fn time_left(run: &Run) -> std::time::Duration {
    run.limits()
        .time_left(run.spent())
        .try_into()
        .unwrap_or_default()
}

/// How long something took, as a run counts it.
fn elapsed(took: std::time::Duration) -> time::Duration {
    time::Duration::try_from(took).unwrap_or(time::Duration::MAX)
}
