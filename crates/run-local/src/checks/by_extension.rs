//! A program that is plugged in and judges the work by what it answers.

use std::collections::BTreeMap;
use std::io;

use yw_domain::commit::CommitSha;
use yw_domain::run::story::{cut_at_word, plain_line};
use yw_extension::{CheckAnswer, CheckRequest, Finding, Verdict};
use yw_extension_host::Called;
use yw_run::output::{OutputEnd, OutputNumber};
use yw_run::{Check, Expect, JudgedBy};

use super::{CheckedOutcome, Judge, KEPT_BYTES, Said, Sitting};
use crate::commands::{Commands, Unfinished};
use crate::extensions::recorded::{Means, Recorded, ask_recorded};
use crate::extensions::{Extensions, Ready};
use crate::settings::ExtensionCheck;
use crate::trees::Trees;

/// What the names of the files begin with that hold what a program answered and what else it printed.
const ANSWER: &str = "check";
const ERRORS: &str = "check-errors";

/// How many characters of one text of a program are told.
const LONGEST: usize = 500;

/// The work that is judged, beside the place where it lies.
#[derive(Clone, Copy)]
pub(crate) struct Work<'w> {
    /// The programs that can judge it.
    pub(crate) extensions: &'w Extensions,
    /// Where all work of the checkout is done.
    pub(crate) trees: &'w Trees,
    /// What the tree stands at.
    pub(crate) commit: &'w CommitSha,
    /// What a program is told of it beside that.
    pub(crate) context: &'w BTreeMap<&'static str, String>,
}

/// A program, and what it is to judge.
pub(super) struct ByExtension<'c> {
    /// What the commands of the run are started with.
    pub(super) commands: &'c Commands<'c>,
    /// The check.
    pub(super) check: &'c ExtensionCheck,
    /// The work.
    pub(super) work: Work<'c>,
}

impl Judge for ByExtension<'_> {
    fn judge(&self, sitting: &Sitting<'_>) -> Result<Said, CheckedOutcome> {
        let name = &self.check.name;
        let id = &self.check.extension;
        if self.commands.is_stopped() {
            return Err(CheckedOutcome::Stopped);
        }
        if sitting.left.is_zero() {
            return Err(CheckedOutcome::OutOfTime);
        }
        let ready = match self.work.extensions.ready(self.check, self.work.trees) {
            Ok(ready) => ready,
            Err(why) => {
                return Ok(Said::Nothing(format!(
                    "The check '{name}' was not made: {}",
                    why.diagnostic()
                )));
            }
        };
        let told = self.call(&ready, sitting);
        let unfinished = |why| CheckedOutcome::of(why, &format!("The check '{name}'"));
        (sitting.verify_tree)().map_err(|error| unfinished(Unfinished::WorkChanged(error)))?;
        let told = match told {
            Ok(told) => told,
            Err(error) => {
                return Ok(Said::NothingNow(format!(
                    "The check '{name}' could not be made: the call of the extension '{id}' could not \
                     be prepared: {error}"
                )));
            }
        };
        let fault = match told.called {
            Called::Answered(CheckAnswer { verdict }) => match verdict {
                Verdict::Passed(covered) => {
                    let covered = line(covered.as_str());
                    let output = format!("It covered: {covered}");
                    return Ok(self.judged(&ready, true, covered, output, told.number));
                }
                Verdict::Violated(covered, findings) => {
                    let covered = line(covered.as_str());
                    let output = listed(&findings);
                    return Ok(self.judged(&ready, false, covered, output, told.number));
                }
                Verdict::Incomplete(reason) => {
                    return Ok(Said::Nothing(format!(
                        "The check '{name}' had too little to judge the work by: {}",
                        line(&reason)
                    )));
                }
                Verdict::Asks(question) => {
                    return Ok(Said::Nothing(format!(
                        "The check '{name}' asks a person to decide first: {}",
                        line(&question)
                    )));
                }
                Verdict::Broken(_) => format!(
                    "the extension '{id}' says each time that it failed itself. What it answered is in {}",
                    told.answer.display()
                ),
            },
            Called::Failed(fault) => format!(
                "the extension '{id}' failed each time: {fault}. What it printed is in {} and {}",
                told.answer.display(),
                told.errors.display()
            ),
            Called::OutOfTime => return Err(CheckedOutcome::OutOfTime),
            Called::Stopped => return Err(CheckedOutcome::Stopped),
        };
        Ok(Said::NothingNow(format!(
            "The check '{name}' could not be made: {fault}"
        )))
    }
}

impl ByExtension<'_> {
    /// Has the program judge the work once.
    fn call(&self, ready: &Ready<'_>, sitting: &Sitting<'_>) -> io::Result<Recorded<CheckAnswer>> {
        let place = sitting.place;
        let tree = place
            .tree
            .to_str()
            .ok_or_else(|| io::Error::other("the path of the tree is not UTF-8"))?;
        let asked = CheckRequest {
            protocol: ready.installed.protocol(),
            check: &self.check.name,
            tree,
            commit: self.work.commit.as_str(),
            settings: &self.check.settings,
            seconds_left: sitting.left.as_secs(),
            context: self.work.context,
        };
        let environment = self.commands.environment();
        let means = Means {
            records: place.records,
            name: &self.check.name,
            files: [ANSWER, ERRORS],
            environment: &environment.of_extension(place.owner, ready.variables),
            barred: &ready.barred,
            time: sitting.left,
            grace: self.commands.grace(),
            stop: self.commands.stop(),
        };
        ask_recorded(&ready.installed, &asked, &means, end_of)
    }

    fn judged(
        &self,
        ready: &Ready<'_>,
        passed: bool,
        covered: String,
        output: String,
        number: OutputNumber,
    ) -> Said {
        let manifest = ready.installed.manifest();
        Said::Judged(Check {
            name: self.check.name.clone(),
            expect: Expect::Pass,
            passed,
            output,
            whole: Some(number),
            by: Some(JudgedBy {
                extension: manifest.id().to_string(),
                version: manifest.version().to_string(),
                protocol: ready.installed.protocol().number(),
                covered,
            }),
        })
    }
}

/// How the program ended, for those who read what it printed.
const fn end_of(called: &Called<CheckAnswer>) -> OutputEnd {
    match called {
        Called::Answered(CheckAnswer { verdict }) => match verdict {
            Verdict::Passed(_) => OutputEnd::Passed,
            Verdict::Violated(..) => OutputEnd::Failed,
            Verdict::Incomplete(_) | Verdict::Broken(_) | Verdict::Asks(_) => OutputEnd::Disturbed,
        },
        Called::Failed(_) => OutputEnd::Disturbed,
        Called::OutOfTime => OutputEnd::OutOfTime,
        Called::Stopped => OutputEnd::Stopped,
    }
}

/// A text of the program as others are told it.
fn line(text: &str) -> String {
    cut_at_word(&plain_line(text), LONGEST)
}

/// The `findings`, one on a line, as many as an agent is told, and how many there are beside those.
fn listed(findings: &[Finding]) -> String {
    let mut listed = String::new();
    for (told, finding) in findings.iter().enumerate() {
        let place = match finding.line {
            Some(at) => format!("{}:{at}", line(&finding.file)),
            None => line(&finding.file),
        };
        let one = format!(
            "{place}: {} ({})\n",
            line(&finding.text),
            line(&finding.rule)
        );
        if listed.len() + one.len() > KEPT_BYTES {
            let left = findings.len() - told;
            listed.push_str(&format!("and {left} more\n"));
            break;
        }
        listed.push_str(&one);
    }
    listed.truncate(listed.trim_end().len());
    listed
}
