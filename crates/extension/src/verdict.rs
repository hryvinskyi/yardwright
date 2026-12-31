//! How a program judged work, as it is written and as it is read.

use serde::{Deserialize, Serialize};

use crate::path::lies_below;
use crate::protocol::{AnswerError, owed};

/// A place where the work breaks a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Finding {
    /// The file, from the top of the folder with the work.
    pub file: String,
    /// The line in it, counted from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(range(min = 1)))]
    pub line: Option<u32>,
    /// The rule, by the name that the program gives it.
    pub rule: String,
    /// What is wrong there.
    pub text: String,
}

/// How the work was judged. In what was read from a program no text is blank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// It keeps the rules.
    Passed {
        /// What the program looked at.
        covered: String,
    },
    /// It breaks a rule in these places, one at least.
    Violated {
        /// What the program looked at.
        covered: String,
        /// The places.
        findings: Vec<Finding>,
    },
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

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
enum Outcome {
    /// The work keeps the rules.
    Passed,
    /// The work breaks a rule in each of the `findings`.
    Violated,
    /// What there is does not suffice for a judgement.
    Incomplete,
    /// The program itself failed.
    Broken,
    /// A person has to decide something first.
    Asks,
}

/// The result as it is written.
#[derive(Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub(crate) struct Said {
    /// The verdict, in one word.
    outcome: Outcome,
    /// What the program looked at. `passed` and `violated` need it.
    #[serde(skip_serializing_if = "Option::is_none")]
    covered: Option<String>,
    /// The places where a rule is broken. `violated` needs one at least, and nothing else has any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    findings: Vec<Finding>,
    /// Why there is no verdict. `incomplete` and `broken` need it.
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    /// What a person has to decide. `asks` needs it.
    #[serde(skip_serializing_if = "Option::is_none")]
    question: Option<String>,
}

impl Said {
    fn of(outcome: Outcome) -> Self {
        Self {
            outcome,
            covered: None,
            findings: Vec::new(),
            reason: None,
            question: None,
        }
    }

    /// The answer that it is.
    ///
    /// # Errors
    /// [`AnswerError::Rule`] with the first rule that it breaks.
    pub(crate) fn judged(self) -> Result<CheckAnswer, AnswerError> {
        if !self.findings.is_empty() && !matches!(self.outcome, Outcome::Violated) {
            return Err(AnswerError::Rule(
                "it tells of broken rules, and its outcome is not 'violated'",
            ));
        }
        let covered = |text| {
            let rule = "it judges the work and does not say what it covered";
            owed(text, rule)
        };
        let reason = |text| owed(text, "it does not judge the work and gives no reason");
        let verdict = match self.outcome {
            Outcome::Passed => Verdict::Passed {
                covered: covered(self.covered)?,
            },
            Outcome::Violated if self.findings.is_empty() => {
                return Err(AnswerError::Rule(
                    "its outcome is 'violated', and it names no broken rule",
                ));
            }
            Outcome::Violated => {
                self.findings.iter().try_for_each(Finding::hold)?;
                Verdict::Violated {
                    covered: covered(self.covered)?,
                    findings: self.findings,
                }
            }
            Outcome::Incomplete => Verdict::Incomplete(reason(self.reason)?),
            Outcome::Broken => Verdict::Broken(reason(self.reason)?),
            Outcome::Asks => {
                let rule = "it asks a person and gives no question";
                Verdict::Asks(owed(self.question, rule)?)
            }
        };
        Ok(CheckAnswer { verdict })
    }
}

impl From<Verdict> for Said {
    fn from(verdict: Verdict) -> Self {
        match verdict {
            Verdict::Passed { covered } => Self {
                covered: Some(covered),
                ..Self::of(Outcome::Passed)
            },
            Verdict::Violated { covered, findings } => Self {
                covered: Some(covered),
                findings,
                ..Self::of(Outcome::Violated)
            },
            Verdict::Incomplete(reason) => Self {
                reason: Some(reason),
                ..Self::of(Outcome::Incomplete)
            },
            Verdict::Broken(reason) => Self {
                reason: Some(reason),
                ..Self::of(Outcome::Broken)
            },
            Verdict::Asks(question) => Self {
                question: Some(question),
                ..Self::of(Outcome::Asks)
            },
        }
    }
}

impl Finding {
    /// That it says what a finding owes.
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
