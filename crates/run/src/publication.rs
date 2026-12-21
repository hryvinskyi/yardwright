use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;

use crate::RunKey;

/// The immutable target and evidence of a publication attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicationTarget {
    /// The run making the attempt.
    pub run: RunKey,
    /// The repository resolved from the actual push target.
    pub repository: String,
    /// The target branch.
    pub base: BranchName,
    /// The assigned source branch.
    pub branch: BranchName,
    /// The full source commit that passed the checks and review.
    pub head: CommitSha,
    /// The primary item followed by every related item.
    pub items: Vec<ItemId>,
    /// The issue numbers included in generated commit messages.
    pub issues: Vec<u64>,
    /// The number of passing required checks.
    pub checks: usize,
}

impl PublicationTarget {
    /// Public evidence contains only generated text and typed identifiers.
    pub fn text(&self) -> (String, String) {
        publication_text(
            &self.run,
            &self.head,
            &self.items,
            &self.issues,
            self.checks,
        )
    }
}

/// The title and body contain only generated text and typed identifiers.
pub fn publication_text(
    run: &RunKey,
    head: &CommitSha,
    items: &[ItemId],
    issues: &[u64],
    checks: usize,
) -> (String, String) {
    let mut body = format!(
        "Run `{}`\n\nChecked commit `{head}`\n\n{checks} required checks passed. Independent review approved the change.\n\nWork items\n",
        run.as_str()
    );
    for item in items {
        let _ = writeln!(body, "- {item}");
    }
    if !issues.is_empty() {
        body.push_str("\nRelated issues\n");
        for issue in issues {
            let _ = writeln!(body, "- #{issue}");
        }
    }
    let title = items.first().map_or_else(
        || "Run change".to_owned(),
        |item| format!("Work item {item}"),
    );
    (title, body)
}

#[cfg(test)]
#[path = "publication_tests.rs"]
mod publication_tests;

/// The durable boundary reached by an attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PublicationPhase {
    /// The exact commit may have been pushed.
    Push,
    /// A create request may have been sent.
    Create,
    /// The forge confirmed that the create request made no change.
    RetryCreate,
    /// A matching pull request is known.
    Found {
        /// The exact pull request to hand off.
        pull: PrRef,
        /// A successful matching create reply was durably recorded.
        created: bool,
    },
}

/// The current durable publication attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicationAttempt {
    /// The checked publication target.
    pub target: PublicationTarget,
    /// The last durable boundary.
    pub phase: PublicationPhase,
}

/// Generates a commit message with the same non-closing references in each commit.
pub fn commit_message(subject: &str, issues: &[u64]) -> String {
    let mut message = subject.to_owned();
    if !issues.is_empty() {
        message.push('\n');
        for issue in issues {
            let _ = write!(message, "\nRefs #{issue}");
        }
    }
    message
}

/// Whether any commit text contains a GitHub closing keyword or an attribution trailer.
pub fn has_disallowed_commit_text(message: &str) -> bool {
    let attribution = message.lines().any(|line| {
        line.split_once(':').is_some_and(|(key, _)| {
            matches!(
                key.trim().to_ascii_lowercase().as_str(),
                "co-authored-by"
                    | "authored-by"
                    | "generated-by"
                    | "assisted-by"
                    | "signed-off-by"
                    | "reviewed-by"
                    | "tested-by"
                    | "acked-by"
                    | "agent"
                    | "ai-assisted"
                    | "session-id"
            )
        })
    });
    let tokens = message.split_whitespace().map(|token| {
        token.trim_matches([
            ':', ',', '.', ';', '(', ')', '[', ']', '`', '*', '"', '\'', '<', '>',
        ])
    });
    let mut tokens = tokens.peekable();
    attribution
        || std::iter::from_fn(|| {
            let token = tokens.next()?;
            let (word, attached) = token.split_once(':').unwrap_or((token, ""));
            let reference = if attached.is_empty() {
                tokens.peek().copied().unwrap_or_default()
            } else {
                attached
            };
            Some(is_closing_keyword(word) && is_issue_reference(reference))
        })
        .any(|closing| closing)
}

fn is_closing_keyword(word: &str) -> bool {
    matches!(
        word.to_ascii_lowercase().as_str(),
        "close"
            | "closes"
            | "closed"
            | "fix"
            | "fixes"
            | "fixed"
            | "resolve"
            | "resolves"
            | "resolved"
    )
}

fn is_issue_reference(word: &str) -> bool {
    word.strip_prefix('#')
        .is_some_and(|number| number.starts_with(|c: char| c.is_ascii_digit()))
        || PrRef::parse(word).is_ok()
        || word.to_ascii_lowercase().contains("github.com/")
            && (word.contains("/issues/") || word.contains("/pull/"))
}
