//! Where a run's pull request lives, and what its text says.

use std::fmt::Write as _;

use thiserror::Error;

use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;

use crate::outcome::{Checks, Review};
use crate::report::Report;

/// The longest title a pull request is given, in characters.
const MOST_TITLE: usize = 200;

/// The forge a repository's pull requests live on, as the person signed in to it.
pub trait Forge {
    /// The open pull request whose head is `branch`, if there is one.
    ///
    /// # Errors
    /// [`ForgeError`] when the forge cannot say.
    fn open_pull_request(&self, branch: &BranchName) -> Result<Option<PrRef>, ForgeError>;

    /// Opens a pull request.
    ///
    /// # Errors
    /// [`ForgeError`] when the forge did not say it opened one, which does not mean it did not.
    fn open(&self, request: &NewPullRequest<'_>) -> Result<PrRef, ForgeError>;

    /// Where a pull request stands.
    ///
    /// # Errors
    /// [`ForgeError`] when the forge cannot say.
    fn state(&self, pull_request: &PrRef) -> Result<PrState, ForgeError>;
}

/// A pull request to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewPullRequest<'a> {
    /// The branch it brings in.
    pub head: &'a BranchName,
    /// The branch it goes into.
    pub base: &'a str,
    /// Its title.
    pub title: &'a str,
    /// Its text.
    pub body: &'a str,
}

/// Where a pull request stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrState {
    /// It waits for a person.
    Open,
    /// It was merged.
    Merged,
    /// It was closed without a merge.
    Closed,
}

/// Why the forge gave no answer.
#[derive(Debug, Error)]
pub enum ForgeError {
    /// Its program could not be run.
    #[error("{program} could not be run: {source}")]
    NotRun {
        /// The program.
        program: String,
        /// Why.
        source: std::io::Error,
    },
    /// It did not answer in time.
    #[error("{0} did not answer in time")]
    OutOfTime(String),
    /// It refused.
    #[error("{program} refused: {said}")]
    Refused {
        /// The program.
        program: String,
        /// What it said.
        said: String,
    },
    /// Its answer could not be read.
    #[error("{program} gave an answer that cannot be read: {answer}")]
    Unreadable {
        /// The program.
        program: String,
        /// The answer.
        answer: String,
    },
}

/// The title and the text of the pull request of `item`: the item's title, what the agent said
/// it did and the choices it made, each check with how it ended, and the review that let it
/// through.
pub fn pull_request_text(
    item: ItemId,
    title: &str,
    report: &Report,
    checks: &Checks,
    review: &Review,
) -> (String, String) {
    let title: String = title.trim().chars().take(MOST_TITLE).collect();
    let mut body = String::new();
    let summary = report.summary.trim();
    if !summary.is_empty() {
        body.push_str(summary);
        body.push_str("\n\n");
    }
    if !report.assumptions.is_empty() {
        body.push_str("## Assumptions\n\nWhere the item left a choice open, the agent chose:\n\n");
        for assumption in &report.assumptions {
            let _ = writeln!(body, "- {}", assumption.trim());
        }
        body.push('\n');
    }
    body.push_str("## Checks\n\n");
    for check in checks.all() {
        let ended = if check.passed { "passed" } else { "failed" };
        let _ = writeln!(body, "- {}: {ended}", check.name);
    }
    body.push_str("\n## Review\n\n");
    body.push_str("A reviewer that did not write the change approved it.\n");
    if !review.findings().is_empty() {
        body.push_str("\nIt noted:\n\n");
        for finding in review.findings() {
            let _ = writeln!(
                body,
                "- `{}:{}`: {}",
                finding.file.as_str(),
                finding.line,
                finding.problem.trim()
            );
        }
    }
    let _ = write!(body, "\n---\nMade by `yw run` for work item {item}.\n");
    (title, body)
}
