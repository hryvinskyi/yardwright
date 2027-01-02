//! The project's own commands that clean up after a tree before it goes.

use std::io;
use std::process::ExitStatus;
use std::time::{Duration, Instant};

use thiserror::Error;
use yw_run::output::OutputEnd;

use crate::checks::Checker;
use crate::commands::{On, ShellCommand, Unfinished};
use crate::executors::StillLent;
use crate::launch::Place;
use crate::settings::CheckCommand;

/// What the names of the files begin with that hold what a command printed.
const OUTPUT: &str = "clean-up";

/// A command that did not clean up.
#[derive(Debug, Error)]
#[error("the clean-up command '{command}' {why}")]
pub struct NotCleaned {
    /// The command, by its name.
    pub command: String,
    /// Why it did not.
    pub why: WhyNotCleaned,
}

/// Why a command did not clean up.
#[derive(Debug, Error)]
pub enum WhyNotCleaned {
    /// It ended by itself, and not well.
    #[error("failed ({0})")]
    Failed(ExitStatus),
    /// The time of all the commands was up before it was done, or before it began.
    #[error("was not done when the time for cleaning up was over")]
    OutOfTime,
    /// A person stopped the commands before it was done, or before it began.
    #[error("was stopped")]
    Stopped,
    /// It could not be started or followed.
    #[error("could not be run: {0}")]
    NotRun(String),
}

impl Checker<'_> {
    /// Runs every one of `commands` at `place`, the ones after a failed one too, for `time` at most,
    /// all of them together. Each runs once. Answers which of them did not clean up.
    pub fn clean_up(
        &self,
        commands: &[CheckCommand],
        place: Place<'_>,
        time: Duration,
    ) -> Vec<NotCleaned> {
        let started = Instant::now();
        let run = |command: &CheckCommand| {
            let left = time.saturating_sub(started.elapsed());
            let why = self.cleaned(command, place, left).err()?;
            Some(NotCleaned {
                command: command.name.clone(),
                why,
            })
        };
        commands.iter().filter_map(run).collect()
    }

    /// Gives up every place that the run was lent for the work at `place`, for `time` at most, all of them
    /// together. Answers which of them are left.
    ///
    /// # Errors
    /// What was lent cannot be read.
    pub fn give_up_places(&self, place: Place<'_>, time: Duration) -> io::Result<Vec<StillLent>> {
        self.commands().executors().map_or_else(
            || Ok(Vec::new()),
            |executors| executors.give_up(self.commands(), place, time),
        )
    }

    fn cleaned(
        &self,
        command: &CheckCommand,
        place: Place<'_>,
        left: Duration,
    ) -> Result<(), WhyNotCleaned> {
        if let Some(on) = &command.on
            && let Some(executors) = self.commands().executors()
        {
            let lent = executors.has_lent(on, place.tree);
            // Nothing was ever there, or it is gone: there is nothing to clean up.
            if !lent.map_err(|error| WhyNotCleaned::NotRun(error.to_string()))? {
                return Ok(());
            }
        }
        // A command that prepares the tree may bear the same name, and the list has both.
        let listed = format!("clean-up: {}", command.name);
        let command = ShellCommand {
            program: &listed,
            kind: OUTPUT,
            command: &command.command,
            on: command.on.as_ref().map(|executor| On {
                executor,
                may_be_made: false,
            }),
            variables: &[],
            evidence_head: None,
            time: None,
        };
        let end = |status: ExitStatus| {
            if status.success() {
                OutputEnd::Passed
            } else {
                OutputEnd::Failed
            }
        };
        let ran = self
            .commands()
            .run(&command, place, left, end, || Ok(()))
            .map_err(|unfinished| match unfinished {
                Unfinished::OwnTimeUp(_) | Unfinished::OutOfTime => WhyNotCleaned::OutOfTime,
                Unfinished::Stopped => WhyNotCleaned::Stopped,
                Unfinished::NotRun(error) => WhyNotCleaned::NotRun(error.to_string()),
                Unfinished::NoPlace(why) | Unfinished::Unfit(why) => WhyNotCleaned::NotRun(why),
                Unfinished::WorkChanged(error) => {
                    WhyNotCleaned::NotRun(error.diagnostic().into_owned())
                }
            })?;
        if ran.status.success() {
            Ok(())
        } else {
            Err(WhyNotCleaned::Failed(ran.status))
        }
    }
}
