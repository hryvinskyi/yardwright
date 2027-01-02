//! The work of the agent that changes the tree, and the commit it ends in.

use std::{fs, io};

use yw_domain::commit::CommitSha;
use yw_run::{
    Assignment, Failure, Given, ItemBrief, Limit, Order, Report, Run, Said, Spent, Step,
    StepCommand, Template, Work, Workplace, after_a_cut, commit_message, implementer_prompt,
    public_questions, work_subject, work_title,
};

use super::ends::{agent_commit, agent_outcome, broken, brought, limit, time_left, tree_failure};
use super::named::readable;
use super::{HOOKS_SEEN, Progress, Rounds};
use crate::metrics::StageMetric;
use crate::settings::ProjectCheck;
use crate::template::pull_request_template;
use crate::tool_servers::from_checkout;

impl Rounds<'_> {
    /// The agent's work on `assignment`, committed.
    pub(super) fn implement(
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
        let beyond_reach = self.beyond_reach(run);
        let changed = self.files_to_hand_over(run, place);
        let handing_over = progress.handing_over(changed.as_deref());
        // Only the first work of a session reads the template, and what follows goes on with that text.
        let begins = assignment == Assignment::Item || handing_over.is_some();
        let fills = begins && self.settings.pull_request.template;
        let own = self.settings.own_template.as_ref();
        let of_repository = if fills && own.is_none() {
            match pull_request_template(self.trees.checkout(), &place.base) {
                Ok(template) => template,
                Err(error) => return (tree_failure(error), Spent::default()),
            }
        } else {
            None
        };
        let template = own
            .filter(|_| fills)
            .map(|own| Template::OfPerson(own.as_str()))
            .or_else(|| of_repository.as_deref().map(Template::OfRepository));
        let views = self.view_names();
        // Work that begins, or goes on with a new step, has nothing of its own to look at yet.
        let pictures = match assignment {
            Assignment::Item | Assignment::NextStep => None,
            Assignment::FailedChecks
            | Assignment::RefusedOnForge
            | Assignment::Findings
            | Assignment::Answers
            | Assignment::Words
            | Assignment::Changes
            | Assignment::Conflicts => run
                .agent_head()
                .and_then(|head| self.pictures_at_hand(progress, head)),
        };
        let word_pictures = self.word_pictures_at_hand(run);
        let change_there = match self.change_there(run, place) {
            Ok(change) => change,
            Err(error) => return (tree_failure(error), Spent::default()),
        };
        let given = run.given();
        let prompt = implementer_prompt(
            item,
            assignment,
            &commands,
            Given {
                template,
                views: &views,
                pictures: pictures.as_ref(),
                word_pictures: Some(&word_pictures),
                beyond_reach: &beyond_reach,
                handing_over,
                work_there: self.work_there(&given, change_there.as_deref()),
                ..given
            },
        );
        if begins {
            progress.by_template = Some(template.is_some());
        }
        let prompt = if run.was_cut_off() {
            after_a_cut(&prompt)
        } else {
            prompt
        };
        let tool_servers = &self.settings.implementer_profile.tool_servers;
        let path = self.agents.path();
        let checkout = self.trees.checkout();
        let tool_servers = match from_checkout(tool_servers, checkout, path.as_deref()) {
            Ok(tool_servers) => tool_servers,
            Err(error) => return (broken(error.to_string()), Spent::default()),
        };
        let order = Order {
            prompt: &prompt,
            work: Work::Implement {
                session: progress.session.as_ref(),
                commands: &commands,
                tool_servers: &tool_servers,
            },
            budget: run.limits().budget_left(run.spent()),
            profile: &self.settings.implementer_profile,
            readable: &readable(item, pictures.as_ref(), &word_pictures),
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
        progress.measure(&launched.outcome);
        let run = &progress.run;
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
        if matches!(answer.said, Said::Done(_) | Said::Asked(_))
            && !crate::launch::fresh_hook_proof(&self.records.join(HOOKS_SEEN))
        {
            let why = format!(
                "{} worked without yw's hooks, so nothing kept it out of the areas others hold. {}",
                self.implementer.program.name(),
                self.implementer.program.without_hooks()
            );
            return (broken(why), spent);
        }
        let private = self.private_directories(place);
        let private: Vec<&str> = private.iter().map(String::as_str).collect();
        let step = match self.report_of(answer.said, progress.session.is_some(), &private) {
            Ok(report) => {
                // What the agent says of its turn is told whatever becomes of the commit.
                progress.hear(&report);
                let run = &progress.run;
                let message = match assignment {
                    Assignment::Item
                    | Assignment::NextStep
                    | Assignment::Answers
                    | Assignment::Words
                    | Assignment::Changes => work_subject(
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
                            progress.tell(report, &self.settings.views);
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
                    Ok(head) if run.may_leave_as_it_is() && self.adds_nothing(run, &head) => {
                        Step::LeftAsItWas
                    }
                    Ok(_) => {
                        progress.tell(report, &self.settings.views);
                        Step::Implemented
                    }
                    Err(error) => broken(error.diagnostic().into_owned()),
                }
            }
            Err(step) => step,
        };
        (step, spent)
    }

    /// `step`, unless it committed work after which git would take what was copied into the tree.
    pub(super) fn ends_what_shows_copies(&self, step: Step, place: &Workplace) -> Step {
        if matches!(step, Step::Implemented | Step::BroughtIn)
            && let Err(error) = self.trees.require_ignored(place)
        {
            return tree_failure(error);
        }
        step
    }

    /// What the implementer reports when its turn ended with a report, or how that turn ended. One
    /// that broke off can go on where it `has_a_session`, and so can one whose questions say nothing
    /// without the directories in `private`: everybody in the project reads what it asks.
    pub(super) fn report_of(
        &self,
        said: Said,
        has_a_session: bool,
        private: &[&str],
    ) -> Result<Report, Step> {
        // Without a session there is nothing to go on with, and the program itself is at fault.
        let broke_off = if has_a_session {
            Step::CutOff
        } else {
            Step::Failed(Failure::AgentFailed)
        };
        Err(match said {
            Said::Done(report) => return Ok(report),
            Said::Asked(questions) => {
                public_questions(&questions, private).map_or(broke_off, Step::Asked)
            }
            Said::OutOfBudget => limit(Limit::Budget),
            Said::Reviewed(_) => broken(format!(
                "{} answered with a review where it was asked for work",
                self.implementer.program.name()
            )),
            Said::Broken(_) => broke_off,
        })
    }

    /// The commands the implementer may run: those of every judge of its pipeline, so that it can judge
    /// its own work, and those the settings add.
    fn agent_commands(&self, run: &Run) -> Vec<String> {
        let mut commands: Vec<String> = self
            .settings
            .checks
            .iter()
            .filter_map(ProjectCheck::command)
            .filter(|check| check.on.is_none())
            .map(|check| check.command.clone())
            .chain(self.settings.commands.iter().cloned())
            .collect();
        let here = run.pipeline().commands().filter(|own| own.on.is_none());
        for StepCommand { command, .. } in here {
            if !commands.contains(command) {
                commands.push(command.clone());
            }
        }
        commands
    }

    /// The checks that the implementer has no command for.
    fn beyond_reach(&self, run: &Run) -> Vec<String> {
        let is_here = |check: &&ProjectCheck| check.command().is_some_and(|here| here.on.is_none());
        let elsewhere = self.settings.checks.iter().filter(|check| !is_here(check));
        let own = run.pipeline().commands().filter(|own| own.on.is_some());
        let names = elsewhere.map(ProjectCheck::name);
        names
            .chain(own.map(|own| own.name.as_str()))
            .map(ToOwned::to_owned)
            .collect()
    }

    /// Whether `head` holds just what the work of `run` began at, or that with what the pull request held
    /// beside it.
    fn adds_nothing(&self, run: &Run, head: &CommitSha) -> bool {
        let Some(began_at) = self.began_at.or(run.began_from()) else {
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
}
