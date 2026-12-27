//! A run's work from its first agent to its pull request: the work of each state done once, and
//! what came of it handed to the run, whose rules say what comes next.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{fs, io};

use serde::{Deserialize, Serialize};

use yw_domain::commit::CommitSha;
use yw_run::output::OutputStage;
use yw_run::{
    AgentProgram, AgentSession, Answer, Assignment, Conflict, Decision, Does, Expect, Failure,
    Given, ItemBrief, Limit, Order, Report, Run, Said, Spent, State, Step, Work, Workplace,
    after_a_cut, commit_message, implementer_prompt, publication_text, reviewer_prompt,
    work_subject, work_title,
};

use crate::checks::{CheckedOutcome, Checker, Judges};
use crate::launch::{Agents, Launched, Outcome, Place};
use crate::metrics::{Stage, StageEvent, StageMetric, StageResult};
use crate::outputs::StageRecords;
use crate::publish::{Publication, PublishError, Publisher, PushEvidence};
use crate::settings::{CheckCommand, RunSettings};
use crate::template::pull_request_template;
use crate::trees::{TreeError, Trees};
use crate::words::{Words, next_words};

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
    /// Whether the implementer was given the repository's template for pull requests, which it fills
    /// with its summary; `None` in a journal from before that was written down, and until the first
    /// round.
    #[serde(default)]
    pub by_template: Option<bool>,
}

impl Progress {
    /// Takes over how `report` tells the whole change, in place of all an earlier one told of it.
    fn tell(&mut self, report: Report) {
        self.title = report.title;
        self.why = report.why;
        self.changes = report.changes;
        self.summary = report.summary;
        self.assumptions = report.assumptions;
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
    /// What the person who runs it says meanwhile, asked for before each piece of work.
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
    /// The directories of this machine that no text for others names, while the run works at `place`.
    pub fn private_directories(&self, place: &Workplace) -> [String; 3] {
        [&place.tree, self.trees.checkout(), self.home]
            .map(|directory| directory.to_string_lossy().into_owned())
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
                let (next, result) = self.step(item, progress, issues, &mut metric);
                let metric = metric.finished(started.elapsed(), result);
                progress = next;
                checkpoint(&progress, Some(StageEvent::Finished(metric)))?;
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

    /// Does the work of the run's state once.
    fn step(
        &self,
        item: &ItemBrief<'_>,
        mut progress: Progress,
        issues: Option<&[u64]>,
        metric: &mut StageMetric,
    ) -> (Progress, StageResult) {
        let Some(place) = progress.run.workplace().cloned() else {
            return (progress, StageResult::Failed);
        };
        let mut checked_head = None;
        let (step, spent) = match progress.run.state().clone() {
            State::Preparing => self.prepare(&place, &progress.run, issues.unwrap_or_default()),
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
            | State::Failed(_)
            | State::Stopped => return (progress, StageResult::Failed),
        };
        let result = StageResult::step(&step);
        progress.run.mark_agent_returned();
        progress.run = apply(&progress.run, step, spent);
        if let Some(head) = checked_head {
            progress.run.record_checked_head(head);
        }
        let result = StageResult::ended(&progress.run).unwrap_or(result);
        (progress, result)
    }

    /// Makes the tree ready for its work. What comes into the branch comes first, so that the tree is
    /// ready for what it holds then; a tree with conflicts in it is made ready before they are.
    fn prepare(&self, place: &Workplace, run: &Run, issues: &[u64]) -> (Step, Spent) {
        let Some(bringing) = run.bringing() else {
            let (failure, spent) = self.make_ready(place, run);
            return (
                failure.unwrap_or_else(|| Step::Prepared(place.clone())),
                spent,
            );
        };
        let bring_in = || {
            self.trees.undo_merge(place)?;
            self.trees.bring_in(place, bringing, issues)
        };
        let conflicts = match bring_in() {
            Ok(conflicts) => !conflicts.is_empty(),
            Err(error) => return (tree_failure(error), Spent::default()),
        };
        if conflicts && let Err(error) = self.trees.undo_merge(place) {
            return (tree_failure(error), Spent::default());
        }
        let (failure, spent) = self.make_ready(place, run);
        (failure.unwrap_or_else(|| brought(bring_in())), spent)
    }

    fn make_ready(&self, place: &Workplace, run: &Run) -> (Option<Step>, Spent) {
        // Work taken up again starts from what the pull request holds, and any other from the base.
        let start = if run.published().is_some() {
            self.trees.clean_head(place)
        } else {
            let base = place.base.clone();
            self.trees.require_at(place, &base).map(|()| base)
        };
        let start = match start {
            Ok(start) => start,
            Err(error) => return (Some(tree_failure(error)), Spent::default()),
        };
        self.required(
            &self.settings.prepare,
            place,
            run,
            &start,
            None,
            "preparation",
        )
    }

    /// The agent's work on `assignment`, committed.
    fn implement(
        &self,
        item: &ItemBrief<'_>,
        assignment: Assignment,
        place: &Workplace,
        progress: &mut Progress,
        issues: Option<&[u64]>,
        metric: &mut StageMetric,
    ) -> (Step, Spent) {
        let run = &progress.run;
        if let Err(error) = self.trees.require_branch(place) {
            return (tree_failure(error), Spent::default());
        }
        let commands = self.agent_commands(run);
        let template = if assignment == Assignment::Item && self.settings.pull_request.template {
            match pull_request_template(self.trees.checkout(), &place.base) {
                Ok(template) => template,
                Err(error) => return (tree_failure(error), Spent::default()),
            }
        } else {
            None
        };
        // Only the first round reads the template, and the rounds after it go on with that text.
        if assignment == Assignment::Item {
            progress.by_template = Some(template.is_some());
        }
        let prompt = implementer_prompt(
            item,
            assignment,
            &commands,
            Given {
                template: template.as_deref(),
                ..run.given()
            },
        );
        let prompt = if run.was_cut_off() {
            after_a_cut(&prompt)
        } else {
            prompt
        };
        let order = Order {
            prompt: &prompt,
            work: Work::Implement {
                session: progress.session.as_ref(),
                commands: &commands,
            },
            budget: run.limits().budget_left(run.spent()),
            profile: &self.settings.implementer_profile,
            readable: item.files.map(|files| files.folder.as_path()),
        };
        if let Err(error) = fs::remove_file(self.records.join(HOOKS_SEEN))
            && error.kind() != io::ErrorKind::NotFound
        {
            return (
                broken("could not reset the implementation hook evidence".into()),
                Spent::default(),
            );
        }
        let launched = match self.records_of(run) {
            Ok(records) => self.agents.launch(
                self.implementer,
                &order,
                self.place(run, place, &records),
                self.trees.time_left(time_left(run)),
            ),
            Err(why) => return (broken(why), Spent::default()),
        };
        let (answer, spent) = agent_outcome(launched, metric);
        match self.trees.head(place) {
            Ok(head) if run.agent_head() == Some(&head) => {}
            Ok(_) => return (agent_commit(), spent),
            Err(error) => return (tree_failure(error), spent),
        }
        let answer = match answer {
            Ok(answer) => answer,
            Err(step) => return (step, spent),
        };
        if let Some(session) = answer.session {
            progress.session = Some(session);
        }
        let step = match answer.said {
            Said::Done(_) | Said::Asked(_)
                if !crate::launch::fresh_hook_proof(&self.records.join(HOOKS_SEEN)) =>
            {
                broken(format!(
                    "{} worked without yw's hooks, so nothing kept it out of the areas others hold. {}",
                    self.implementer.name(),
                    self.implementer.without_hooks()
                ))
            }
            Said::Done(report) => {
                // What the agent says of its turn is told whatever becomes of the commit.
                progress.reply.clone_from(&report.reply);
                let private = self.private_directories(place);
                let private = private.each_ref().map(String::as_str);
                let message = match assignment {
                    Assignment::Item
                    | Assignment::NextStep
                    | Assignment::Answers
                    | Assignment::Words => work_subject(
                        item.id,
                        self.settings
                            .describe
                            .then(|| work_title(&report.title, item.title, &private)),
                    ),
                    Assignment::FailedChecks | Assignment::RefusedOnForge => {
                        "Address check results".to_owned()
                    }
                    Assignment::Findings => "Address review findings".to_owned(),
                    Assignment::Conflicts => {
                        let step = run.bringing().map_or_else(
                            || broken("nothing comes into the branch of this run".to_owned()),
                            |bringing| {
                                brought(self.trees.settle(
                                    place,
                                    bringing,
                                    issues.unwrap_or_default(),
                                    |file| report.names(file),
                                ))
                            },
                        );
                        if step == Step::BroughtIn {
                            progress.tell(report);
                        }
                        return (step, spent);
                    }
                };
                match self.trees.commit(
                    &place.tree,
                    &commit_message(&message, issues.unwrap_or_default()),
                ) {
                    // The same commit would only be refused again.
                    Ok(head)
                        if assignment == Assignment::RefusedOnForge
                            && run.agent_head() == Some(&head) =>
                    {
                        broken("the agent found nothing to change for the checks that refuse the pull request".to_owned())
                    }
                    Ok(head) if run.may_leave_as_it_is() && self.adds_nothing(&head) => {
                        Step::LeftAsItWas
                    }
                    Ok(_) => {
                        progress.tell(report);
                        Step::Implemented
                    }
                    Err(error) => broken(error.diagnostic().to_owned()),
                }
            }
            Said::Asked(questions) => Step::Asked(questions),
            Said::OutOfBudget => limit(Limit::Budget),
            Said::Reviewed(_) => broken(format!(
                "{} answered with a review where it was asked for work",
                self.implementer.name()
            )),
            // Without a session there is nothing to go on with, and the program itself is at fault.
            Said::Broken(_) if progress.session.is_some() => Step::CutOff,
            Said::Broken(_) => Step::Failed(Failure::AgentFailed),
        };
        (step, spent)
    }

    /// The commands the implementer may run: those of every judge of its pipeline, so that it can judge
    /// its own work, and those the settings add.
    fn agent_commands(&self, run: &Run) -> Vec<String> {
        let mut commands: Vec<String> = self
            .settings
            .checks
            .iter()
            .map(|check| check.command.clone())
            .chain(self.settings.commands.iter().cloned())
            .collect();
        for command in run.pipeline().commands() {
            if !commands.iter().any(|known| known == command) {
                commands.push(command.to_owned());
            }
        }
        commands
    }

    /// Whether `head` holds just what the work began at, or that with what the pull request held
    /// beside it.
    fn adds_nothing(&self, head: &CommitSha) -> bool {
        let Some(began_at) = self.began_at else {
            return false;
        };
        began_at == head
            || self.shown.is_some_and(|shown| {
                self.trees
                    .joins(head, began_at, shown)
                    .unwrap_or_else(|error| {
                        tracing::debug!(%error, "what a commit joins could not be read");
                        false
                    })
            })
    }

    /// The commands that judge the work in the step the run stands on, and how each has to end.
    fn judges(&self, run: &Run) -> (Cow<'_, [CheckCommand]>, Expect) {
        match run.step_now().map(|step| &step.does) {
            Some(Does::Checks(yw_run::Judges::Own { commands, expect })) => {
                (commands.iter().map(CheckCommand::from).collect(), *expect)
            }
            _ => (Cow::Borrowed(&self.settings.checks), Expect::Pass),
        }
    }

    /// The judges of the run's step on the work.
    fn check(&self, place: &Workplace, run: &Run, proof: &mut Option<CommitSha>) -> (Step, Spent) {
        let head = match self.trees.clean_head(place) {
            Ok(head) => head,
            Err(error) => return (tree_failure(error), Spent::default()),
        };
        let records = match self.records_of(run) {
            Ok(records) => records,
            Err(why) => return (broken(why), Spent::default()),
        };
        let (commands, expect) = self.judges(run);
        let judges = Judges {
            commands: &commands,
            expect,
            evidence_head: None,
        };
        let checked = self.checker.run_stage(
            judges,
            self.place(run, place, &records),
            self.trees.time_left(time_left(run)),
            || self.trees.require_at(place, &head),
        );
        let spent = Spent::time(elapsed(checked.took));
        let step = match checked.outcome {
            CheckedOutcome::Ran(checks) => {
                *proof = Some(head);
                Step::Checked(checks)
            }
            other => check_failure(other),
        };
        (step, spent)
    }

    /// Another agent's review of the work, which must leave the tree as it found it.
    fn review(
        &self,
        item: &ItemBrief<'_>,
        place: &Workplace,
        progress: &Progress,
        metric: &mut StageMetric,
    ) -> (Step, Spent) {
        let run = &progress.run;
        let Some(checks) = run.checks() else {
            return (
                broken("there are no checks to review by".to_owned()),
                Spent::default(),
            );
        };
        let Some(at) = run.checked_head() else {
            return (Step::Recheck, Spent::default());
        };
        if let Err(error) = self.trees.require_at(place, at) {
            return (tree_failure(error), Spent::default());
        }
        let prepared = self.records_of(run).and_then(|records| {
            let diff = self
                .trees
                .diff(&place.tree, &place.base, at)
                .map_err(|error| error.diagnostic().to_owned())?;
            Ok((records, diff))
        });
        let (records, diff) = match prepared {
            Ok(prepared) => prepared,
            Err(why) => return (broken(why), Spent::default()),
        };
        let prompt = reviewer_prompt(
            item,
            &diff,
            checks,
            run.clarifications(),
            run.heard(),
            &progress.reply,
        );
        let order = Order {
            prompt: &prompt,
            work: Work::Review,
            budget: run.limits().budget_left(run.spent()),
            profile: &self.settings.reviewer_profile,
            readable: item.files.map(|files| files.folder.as_path()),
        };
        let launched = self.agents.launch(
            self.reviewer,
            &order,
            self.place(run, place, &records),
            self.trees.time_left(time_left(run)),
        );
        let (answer, spent) = agent_outcome(launched, metric);
        if let Err(error) = self.trees.require_branch(place) {
            return (tree_failure(error), spent);
        }
        match self.trees.is_at(&place.tree, at) {
            Ok(true) => {}
            Ok(false) => {
                let step = match self.trees.restore(&place.tree, at) {
                    Ok(()) => Step::Failed(Failure::ReviewerChangedTheWork),
                    Err(error) => broken(format!(
                        "the reviewer changed the work and git could not restore it: {}",
                        error.diagnostic()
                    )),
                };
                return (step, spent);
            }
            Err(error) => return (broken(error.diagnostic().to_owned()), spent),
        }
        let answer = match answer {
            Ok(answer) => answer,
            Err(step) => return (step, spent),
        };
        let step = match answer.said {
            Said::Reviewed(review) => Step::Reviewed(review),
            Said::OutOfBudget => limit(Limit::Budget),
            Said::Done(_) | Said::Asked(_) => broken(format!(
                "{} ended its review without a verdict",
                self.reviewer.name()
            )),
            Said::Broken(_) => Step::CutOff,
        };
        (step, spent)
    }

    /// The work published that every judge of its pipeline passed: a pipeline with a review has it
    /// approved.
    fn publish(
        &self,
        item: &ItemBrief<'_>,
        place: &Workplace,
        progress: &Progress,
    ) -> (Step, Spent) {
        let run = &progress.run;
        let (Some(checks), Some(head)) = (run.checks(), run.checked_head()) else {
            return (Step::Recheck, Spent::default());
        };
        if run.pipeline().has_review() {
            let Some(review) = run.review() else {
                return (Step::Recheck, Spent::default());
            };
            if review.decision() != Decision::Approve {
                return (
                    broken("there is no checked and approved work to publish".to_owned()),
                    Spent::default(),
                );
            }
        }
        if let Err(error) = self.trees.require_at(place, head) {
            return (tree_failure(error), Spent::default());
        }
        let started = std::time::Instant::now();
        let (failure, spent) = self.required(
            &self.settings.before_push,
            place,
            run,
            head,
            Some(head),
            "before push",
        );
        if let Some(failure) = failure {
            return (failure, spent);
        }
        if self.stop.load(Ordering::Relaxed) {
            return (Step::Stopped, spent);
        }
        if started.elapsed() >= time_left(run) {
            return (limit(Limit::Time), spent);
        }
        let (title, body) = publication_text(
            run.key(),
            head,
            &[item.id],
            &[],
            checks.all().len(),
            !run.pipeline().has_review(),
        );
        let evidence = PushEvidence {
            head,
            expected_remote: self.began_at,
        };
        let step = match self
            .publisher
            .publish(place, &self.settings.base, evidence, &title, &body)
        {
            Ok(Publication::Rebased(onto)) => Step::Rebased(onto),
            Ok(Publication::Opened(pull_request)) => Step::Published(pull_request),
            Err(PublishError::Tree(error)) => tree_failure(error),
            Err(PublishError::Policy(why)) => Step::Failed(Failure::WorkChanged(why)),
            Err(PublishError::Forge(_)) => {
                broken("the forge could not open the pull request".to_owned())
            }
        };
        (step, Spent::time(elapsed(started.elapsed())))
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

/// Runs the required pre-push commands on the approved object.
///
/// # Errors
/// The run step and elapsed time when stopped or when required evidence is absent.
pub fn before_publication(
    checker: &Checker<'_>,
    trees: &Trees,
    settings: &RunSettings,
    records: &Path,
    run: &Run,
    stop: &AtomicBool,
) -> Result<Spent, (Step, Spent)> {
    if stop.load(Ordering::Relaxed) {
        return Err((Step::Stopped, Spent::default()));
    }
    let (Some(place), Some(head)) = (run.workplace(), run.checked_head()) else {
        return Err((
            broken("the approved commit is unavailable".to_owned()),
            Spent::default(),
        ));
    };
    // A resumed attempt may have waited while its tree changed. Check the
    // recorded commit before asking for evidence as well as after each command.
    if !settings.before_push.is_empty()
        && let Err(error) = trees.require_at(place, head)
    {
        return Err((tree_failure(error), Spent::default()));
    }
    let (failure, spent) = RequiredChecks {
        checker,
        trees,
        records,
    }
    .run(
        &settings.before_push,
        place,
        run,
        head,
        Some(head),
        "before push",
    );
    if let Some(failure) = failure {
        return Err((failure, spent));
    }
    if stop.load(Ordering::Relaxed) {
        return Err((Step::Stopped, spent));
    }
    Ok(spent)
}

struct RequiredChecks<'a> {
    checker: &'a Checker<'a>,
    trees: &'a Trees,
    records: &'a Path,
}

impl RequiredChecks<'_> {
    fn run(
        &self,
        commands: &[CheckCommand],
        place: &Workplace,
        run: &Run,
        head: &CommitSha,
        evidence_head: Option<&CommitSha>,
        stage: &str,
    ) -> (Option<Step>, Spent) {
        if commands.is_empty() {
            return (None, Spent::default());
        }
        let records = match records_of(self.records, run) {
            Ok(records) => records,
            Err(why) => return (Some(broken(why)), Spent::default()),
        };
        let judges = Judges {
            commands,
            expect: Expect::Pass,
            evidence_head,
        };
        let checked = self.checker.run_stage(
            judges,
            step_place(run, place, &records),
            self.trees.time_left(time_left(run)),
            || self.trees.require_at(place, head),
        );
        let failure = match checked.outcome {
            CheckedOutcome::Ran(checks) if checks.passed() => None,
            CheckedOutcome::Ran(checks) => {
                let failed: Vec<_> = checks
                    .all()
                    .iter()
                    .filter(|check| !check.passed)
                    .map(|check| check.name.as_str())
                    .collect();
                Some(broken(format!(
                    "required commands failed {stage}: {}",
                    failed.join(", ")
                )))
            }
            other => Some(check_failure(other)),
        };
        (failure, Spent::time(elapsed(checked.took)))
    }
}

/// Each state and round keeps its records in its own directory.
fn records_of(root: &Path, run: &Run) -> Result<StageRecords, String> {
    let mut name = format!("{}-{}", run.fixes(), run.state().name());
    if run.asked() > 0 {
        let _ = write!(name, "-after-{}-answers", run.asked());
    }
    let words = run.told().len() + run.heard().len();
    if words > 0 {
        let _ = write!(name, "-after-{words}-words");
    }
    let stage = OutputStage::of(run.state().plain());
    let round = run.fixes().saturating_add(1);
    let dir = root.join(&name);
    StageRecords::make(root, name, stage, round)
        .map_err(|error| format!("{} could not be made: {error}", dir.display()))
}

/// Where the commands print to that prepare the tree opened for the member of `run`.
///
/// # Errors
/// The directory cannot be made.
pub fn opening_records(records: &Path, run: &Run) -> io::Result<StageRecords> {
    let round = run.fixes().saturating_add(1);
    StageRecords::make(records, "opened".to_owned(), OutputStage::Opening, round)
}

fn step_place<'p>(run: &'p Run, place: &'p Workplace, records: &'p StageRecords) -> Place<'p> {
    Place {
        run: run.key(),
        tree: &place.tree,
        records,
    }
}

/// The accounting is independent of the command's verdict and later tree checks.
fn agent_outcome(launched: Launched, metric: &mut StageMetric) -> (Result<Answer, Step>, Spent) {
    let took = elapsed(launched.took);
    let result = match launched.outcome {
        Outcome::Answered(answer) => {
            metric.agent_answer(launched.reported_model, &answer);
            let spent = Spent::agent(took, answer.cost, answer.tokens);
            return (Ok(answer), spent);
        }
        Outcome::IsolationRefused { reason, answer } => {
            if let Some(answer) = &answer {
                metric.agent_answer(launched.reported_model, answer);
            }
            let spent = answer.map_or_else(
                || Spent::time(took),
                |answer| Spent::agent(took, answer.cost, answer.tokens),
            );
            return (Err(Step::Failed(Failure::WorkChanged(reason))), spent);
        }
        Outcome::OutOfTime => limit(Limit::Time),
        Outcome::RoleTimedOut => limit(Limit::RoleTime),
        Outcome::Stopped => Step::Stopped,
        Outcome::NotRun(why) => broken(why),
    };
    (Err(result), Spent::agent(took, None, None))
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

fn check_failure(outcome: CheckedOutcome) -> Step {
    match outcome {
        CheckedOutcome::OutOfTime => limit(Limit::Time),
        CheckedOutcome::Stopped => Step::Stopped,
        CheckedOutcome::WorkChanged(why) => Step::Failed(Failure::WorkChanged(why)),
        CheckedOutcome::NotRun(why) => broken(why),
        CheckedOutcome::HeldUp(why) => Step::HeldUp(why),
        CheckedOutcome::Ran(_) => broken("required commands did not prove the work".to_owned()),
    }
}

/// What came of a merge that leaves these conflicts.
fn brought(left: Result<Vec<Conflict>, TreeError>) -> Step {
    match left {
        Ok(conflicts) if conflicts.is_empty() => Step::BroughtIn,
        Ok(conflicts) => Step::Conflicts(conflicts),
        Err(error) => tree_failure(error),
    }
}

fn tree_failure(error: TreeError) -> Step {
    Step::Failed(Failure::WorkChanged(error.diagnostic().to_owned()))
}

fn agent_commit() -> Step {
    Step::Failed(Failure::WorkChanged(
        "the implementer changed the branch commit".to_owned(),
    ))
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
