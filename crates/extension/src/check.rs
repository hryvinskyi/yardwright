//! The call by which a program judges work.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::path::lies_below;
use crate::protocol::{AnswerError, Asking, Operation, Protocol, answer, owed};
use crate::settings::Settings;

/// What a program is asked to judge.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct CheckRequest<'a> {
    /// The version of the calls that the rest is written by.
    pub protocol: Protocol,
    /// What the check is called where it is set up. One program can be several checks.
    pub check: &'a str,
    /// The folder with the work, as a full path.
    pub tree: &'a str,
    /// The commit that the folder stands at.
    pub commit: &'a str,
    /// What this check is set to.
    pub settings: &'a Settings,
    /// How many seconds are left. The program is stopped after them.
    pub seconds_left: u64,
    /// What the asking side tells of the work beside that, by names that it chooses.
    pub context: &'a BTreeMap<&'a str, String>,
}

/// What a program looked at, in its words. They are not blank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coverage(String);

impl Coverage {
    /// The words.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A place where the work breaks a rule. Its texts are as the program wrote them and none is blank.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Finding {
    /// The file, from the top of the folder with the work.
    pub file: String,
    /// The line in it, counted from 1.
    pub line: Option<u32>,
    /// The rule, by the name that the program gives it.
    pub rule: String,
    /// What is wrong there.
    pub text: String,
}

/// How the work was judged. The texts are as the program wrote them and none is blank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// It keeps the rules.
    Passed(Coverage),
    /// It breaks a rule in these places, one at least.
    Violated(Coverage, Vec<Finding>),
    /// What there is does not suffice for a judgement, and why.
    Incomplete(String),
    /// The program itself failed, and why.
    Broken(String),
    /// A person has to decide this question first.
    Asks(String),
}

/// What a program answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckAnswer {
    /// How the work was judged.
    pub verdict: Verdict,
}

impl Asking for CheckRequest<'_> {
    const OPERATION: Operation = Operation::Check;
    type Answer = CheckAnswer;

    fn read(id: &str, printed: &[u8]) -> Result<CheckAnswer, AnswerError> {
        let said: Said = answer(id, Self::OPERATION, printed)?;
        let findings = said.findings;
        if !findings.is_empty() && !matches!(said.outcome, Outcome::Violated) {
            return Err(AnswerError::Rule(
                "it tells of broken rules, and its outcome is not 'violated'",
            ));
        }
        let covered = owed(
            said.covered,
            "it judges the work and does not say what it covered",
        )
        .map(Coverage);
        let reason = owed(
            said.reason,
            "it does not judge the work and gives no reason",
        );
        let verdict = match said.outcome {
            Outcome::Passed => Verdict::Passed(covered?),
            Outcome::Violated if findings.is_empty() => {
                return Err(AnswerError::Rule(
                    "its outcome is 'violated', and it names no broken rule",
                ));
            }
            Outcome::Violated => {
                findings.iter().try_for_each(Finding::hold)?;
                Verdict::Violated(covered?, findings)
            }
            Outcome::Incomplete => Verdict::Incomplete(reason?),
            Outcome::Broken => Verdict::Broken(reason?),
            Outcome::Asks => Verdict::Asks(owed(
                said.question,
                "it asks a person and gives no question",
            )?),
        };
        Ok(CheckAnswer { verdict })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Passed,
    Violated,
    Incomplete,
    Broken,
    Asks,
}

/// The result as it is written.
#[derive(Deserialize)]
struct Said {
    outcome: Outcome,
    covered: Option<String>,
    #[serde(default)]
    findings: Vec<Finding>,
    reason: Option<String>,
    question: Option<String>,
}

impl Finding {
    /// Whether it says what a finding owes.
    fn hold(&self) -> Result<(), AnswerError> {
        if self.rule.trim().is_empty() || self.text.trim().is_empty() {
            return Err(AnswerError::Rule(
                "it tells of a broken rule without its name or without what is wrong",
            ));
        }
        if self.line == Some(0) {
            return Err(AnswerError::Rule("it names the line 0, and the first is 1"));
        }
        if !lies_below(&self.file) {
            return Err(AnswerError::Rule(
                "it names a file by another path than one from the top of the work",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
