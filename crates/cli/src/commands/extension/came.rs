//! What `yw extension call` tells of a call.

use std::path::PathBuf;
use std::process::ExitCode;

use serde::Serialize;
use yw_domain::run::story::plain_line;
use yw_extension::{CheckAnswer, Finding, Verdict};
use yw_extension_host::{Called, Installed};
use yw_run_local::{JudgedByHand, WorkByHand};

use crate::cli::CallExtensionArgs;

/// What came of a call.
#[derive(Serialize)]
pub(super) struct Came {
    extension: String,
    version: String,
    commit: String,
    outcome: Outcome,
    /// What the extension looked at, when it says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    covered: Option<String>,
    findings: Vec<Finding>,
    /// Why there is no verdict, when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    /// The beginning of what the extension printed beside its answer.
    pub(super) errors: String,
    /// The folder with the files of the call, when they stay.
    #[serde(skip_serializing_if = "Option::is_none")]
    kept: Option<PathBuf>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Passed,
    Violated,
    Incomplete,
    Broken,
    Asks,
    /// It gave no answer that the protocol knows.
    Failed,
    OutOfTime,
    Stopped,
    /// The work was not the same any more afterwards.
    WorkChanged,
}

/// What the exit status of a call says.
#[derive(Clone, Copy)]
pub(super) enum Judgement {
    Passed,
    Violated,
    NoVerdict,
}

impl Judgement {
    pub(super) fn exit_code(self) -> ExitCode {
        ExitCode::from(match self {
            Self::Passed => 0,
            Self::Violated => 1,
            Self::NoVerdict => 4,
        })
    }
}

impl Came {
    pub(super) fn of(
        installed: &Installed,
        work: &WorkByHand,
        judged: JudgedByHand,
        args: &CallExtensionArgs,
    ) -> Self {
        let mut came = Self {
            extension: installed.id().to_string(),
            version: installed.version().to_string(),
            commit: work.commit().to_string(),
            outcome: Outcome::WorkChanged,
            covered: None,
            findings: Vec::new(),
            reason: None,
            errors: judged.errors,
            kept: args.keep.clone(),
        };
        if !judged.is_unchanged {
            return came;
        }
        let (outcome, reason) = match judged.called {
            Called::Answered(CheckAnswer { verdict }) => match verdict {
                Verdict::Passed { covered } => {
                    came.covered = Some(covered);
                    (Outcome::Passed, None)
                }
                Verdict::Violated { covered, findings } => {
                    came.covered = Some(covered);
                    came.findings = findings;
                    (Outcome::Violated, None)
                }
                Verdict::Incomplete(reason) => (Outcome::Incomplete, Some(reason)),
                Verdict::Broken(reason) => (Outcome::Broken, Some(reason)),
                Verdict::Asks(question) => (Outcome::Asks, Some(question)),
            },
            Called::Failed(fault) => (Outcome::Failed, Some(fault.to_string())),
            Called::OutOfTime => (Outcome::OutOfTime, None),
            Called::Stopped => (Outcome::Stopped, None),
        };
        came.outcome = outcome;
        came.reason = reason;
        came
    }

    pub(super) const fn end(&self) -> Judgement {
        match self.outcome {
            Outcome::Passed => Judgement::Passed,
            Outcome::Violated => Judgement::Violated,
            Outcome::Incomplete
            | Outcome::Broken
            | Outcome::Asks
            | Outcome::Failed
            | Outcome::OutOfTime
            | Outcome::Stopped
            | Outcome::WorkChanged => Judgement::NoVerdict,
        }
    }

    pub(super) fn text(&self) -> String {
        let reason = plain_line(self.reason.as_deref().unwrap_or_default());
        let said = match self.outcome {
            Outcome::Passed => "the work keeps its rules".to_owned(),
            Outcome::Violated => "the work breaks its rules in the places above".to_owned(),
            Outcome::Incomplete => {
                format!("there is no verdict, as it had too little to judge by: {reason}")
            }
            Outcome::Broken => format!("there is no verdict, as it says that it failed: {reason}"),
            Outcome::Asks => {
                format!("there is no verdict before a person has decided this: {reason}")
            }
            Outcome::Failed => format!("there is no verdict, as it failed: {reason}"),
            Outcome::OutOfTime => {
                "there is no verdict, as it was ended when its time was up".to_owned()
            }
            Outcome::Stopped => "there is no verdict, as it was stopped".to_owned(),
            Outcome::WorkChanged => {
                "its answer does not count, as the work was changed during the call. An extension only \
                 reads the work"
                    .to_owned()
            }
        };
        let mut lines: Vec<String> = self.findings.iter().map(place_and_rule).collect();
        let who = format!("{} {}", self.extension, self.version);
        let end = if said.ends_with(['.', '!', '?']) {
            ""
        } else {
            "."
        };
        lines.push(format!("{who}: {said}{end}"));
        if let Some(covered) = &self.covered {
            lines.push(format!("It covered: {}", plain_line(covered)));
        }
        lines.push(format!("Commit: {}", self.commit));
        if let Some(kept) = &self.kept {
            lines.push(format!("The files of the call are in {}", kept.display()));
        }
        lines.join("\n")
    }
}

fn place_and_rule(finding: &Finding) -> String {
    let line = finding
        .line
        .map_or_else(String::new, |line| format!(":{line}"));
    format!(
        "{}{line}: {} ({})",
        plain_line(&finding.file),
        plain_line(&finding.text),
        plain_line(&finding.rule)
    )
}
