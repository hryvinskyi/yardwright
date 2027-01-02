//! A command of the person's own that judges the work by how it ends.

use std::fs;
use std::io;
use std::path::Path;
use std::process::ExitStatus;

use yw_domain::commit::CommitSha;
use yw_run::output::OutputEnd;
use yw_run::{Check, Expect};

use super::{CheckedOutcome, Judge, Said, Sitting, last_lines};
use crate::commands::{Commands, Exit, NOT_THE_WORK, On, ShellCommand, Unfinished};
use crate::settings::ExecutorName;

/// What the names of the files begin with that hold what a check printed.
const OUTPUT: &str = "check";

/// A command, and what it has to do for the work to pass.
pub(super) struct ByCommand<'c> {
    /// What runs it.
    pub(super) commands: &'c Commands<'c>,
    /// What a person calls it.
    pub(super) name: &'c str,
    /// What `sh` runs.
    pub(super) command: &'c str,
    /// The place that it runs in instead of this machine.
    pub(super) on: Option<&'c ExecutorName>,
    /// How it has to end.
    pub(super) expect: Expect,
    /// The commit it looks for evidence of, outside the tree; none for one that judges the tree.
    pub(super) evidence_head: Option<&'c CommitSha>,
}

impl Judge for ByCommand<'_> {
    fn judge(&self, sitting: &Sitting<'_>) -> Result<Said, CheckedOutcome> {
        let name = self.name;
        let unfinished = |why| CheckedOutcome::of(why, &format!("The check '{name}'"));
        let command = ShellCommand {
            program: name,
            kind: OUTPUT,
            command: self.command,
            on: self.on.map(|executor| On {
                executor,
                may_be_made: true,
            }),
            variables: &[],
            evidence_head: self.evidence_head,
            time: None,
        };
        let end = |status| judged_end(verdict(status, self.expect), self.expect);
        let ran = self.commands.run(
            &command,
            sitting.place,
            sitting.left,
            end,
            sitting.verify_tree,
        );
        let ran = match ran {
            Ok(ran) => ran,
            Err(Unfinished::NoPlace(why)) => {
                return Ok(Said::NothingNow(format!(
                    "The check '{name}' could not be run: {why}"
                )));
            }
            Err(Unfinished::Unfit(why)) => {
                return Ok(Said::Nothing(format!(
                    "The check '{name}' was not run: {why}"
                )));
            }
            Err(
                why @ (Unfinished::OwnTimeUp(_)
                | Unfinished::OutOfTime
                | Unfinished::Stopped
                | Unfinished::NotRun(_)
                | Unfinished::WorkChanged(_)),
            ) => return Err(unfinished(why)),
        };
        let passed = match verdict(ran.status, self.expect) {
            Verdict::Passed => true,
            Verdict::Failed => false,
            Verdict::NotTheWork => {
                return Ok(Said::NothingNow(format!(
                    "The check '{name}' says each time that something other than the work made it \
                     fail (exit status {NOT_THE_WORK}). What it printed is in {}",
                    ran.printed.display()
                )));
            }
            Verdict::Nothing => {
                return Ok(Said::Nothing(format!(
                    "The command '{name}' had to fail on the work, but it was not found, could not \
                     be started or was ended by a signal ({}), which says nothing of the \
                     work. What it printed is in {}",
                    ran.status,
                    ran.printed.display()
                )));
            }
        };
        let output =
            end_of_file(&ran.printed).map_err(|error| unfinished(Unfinished::NotRun(error)))?;
        Ok(Said::Judged(Check {
            name: name.to_owned(),
            expect: self.expect,
            passed,
            output,
            whole: Some(ran.number),
            by: None,
        }))
    }
}

/// What the end of a command says of the work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    /// The command ended as it had to.
    Passed,
    /// It did not.
    Failed,
    /// The command says that something other than the work made it fail.
    NotTheWork,
    /// The command failed as it had to, and not because of the work: it never came to judge it.
    Nothing,
}

/// What `status` says of the work where the command had to end as `expect` says. A command that is not
/// there or crashes fails too, and that confirms no failure that the work was to show.
fn verdict(status: ExitStatus, expect: Expect) -> Verdict {
    match (expect, Exit::of(status)) {
        (_, Exit::NotTheWork) => Verdict::NotTheWork,
        (Expect::Pass, Exit::Succeeded) | (Expect::Fail, Exit::Failed) => Verdict::Passed,
        (Expect::Pass, Exit::Failed | Exit::NotStarted | Exit::Killed)
        | (Expect::Fail, Exit::Succeeded) => Verdict::Failed,
        (Expect::Fail, Exit::NotStarted | Exit::Killed) => Verdict::Nothing,
    }
}

/// How a command ended that had to end as `expect` says, for those who read what it printed.
const fn judged_end(verdict: Verdict, expect: Expect) -> OutputEnd {
    match (verdict, expect) {
        (Verdict::Passed, Expect::Pass) => OutputEnd::Passed,
        (Verdict::Failed, Expect::Pass) => OutputEnd::Failed,
        (Verdict::Passed, Expect::Fail) => OutputEnd::ExpectedFailure,
        (Verdict::Failed, Expect::Fail) => OutputEnd::UnexpectedPass,
        (Verdict::NotTheWork | Verdict::Nothing, _) => OutputEnd::Disturbed,
    }
}

/// The last lines of what a check printed.
fn end_of_file(log: &Path) -> io::Result<String> {
    Ok(last_lines(&fs::read(log)?))
}

#[cfg(test)]
#[path = "by_command_tests.rs"]
mod tests;
