use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::story::Story;

use crate::RunKey;

mod account;
mod answer;
mod closing;
mod markdown;
mod public;
mod subject;

pub use account::{Account, Layout, Looks, SaidView, public_story};
pub use answer::answer_of;
pub use closing::has_disallowed_commit_text;
pub use public::{public_answer, public_questions};
pub use subject::{work_subject, work_title};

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
    /// The full source commit that passed the checks, and the review unless nobody made one.
    pub head: CommitSha,
    /// The primary item followed by every related item.
    pub items: Vec<ItemId>,
    /// The issue numbers included in generated commit messages.
    pub issues: Vec<u64>,
    /// The number of passing required checks.
    pub checks: usize,
    /// Whether nobody but its author reviewed the work. A record that does not say was reviewed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unreviewed: bool,
    /// What the work is, where the repository lets its pull requests say so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<Account>,
    /// Why the change is made and what it brings, as plain text and wherever the implementer told
    /// it, also where the pull request says nothing of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story: Option<Story>,
}

impl PublicationTarget {
    /// The title and body: generated text and typed identifiers, and the account of the work where
    /// there is one. They come from this record alone, so the text that an open pull request was
    /// given is known again whatever the settings say since.
    pub fn text(&self) -> (String, String) {
        let (title, body) = publication_text(
            &self.run,
            &self.head,
            &self.items,
            &self.issues,
            self.checks,
            self.unreviewed,
        );
        match &self.account {
            None => (title, body),
            Some(account) => (
                account.title.clone().unwrap_or(title),
                account.body(self.story.as_ref(), &body),
            ),
        }
    }
}

/// The title and body contain only generated text and typed identifiers. They say of `unreviewed` work
/// that nobody reviewed it.
pub fn publication_text(
    run: &RunKey,
    head: &CommitSha,
    items: &[ItemId],
    issues: &[u64],
    checks: usize,
    unreviewed: bool,
) -> (String, String) {
    let review = if unreviewed {
        "No independent review was made."
    } else {
        "Independent review approved the change."
    };
    let mut body = format!(
        "Run `{}`\n\nChecked commit `{head}`\n\n{checks} required checks passed. {review}\n\nWork items\n",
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
    /// The pull request that the run began in shows the commit. The run did not make it, check it or
    /// have it reviewed.
    BeganIn {
        /// The pull request.
        pull: PrRef,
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

impl PublicationAttempt {
    /// The pull request that shows the commit, whoever made that one; none until it is known.
    pub const fn shown_in(&self) -> Option<&PrRef> {
        match &self.phase {
            PublicationPhase::Found { pull, .. } | PublicationPhase::BeganIn { pull } => Some(pull),
            PublicationPhase::Push | PublicationPhase::Create | PublicationPhase::RetryCreate => {
                None
            }
        }
    }

    /// The pull request in which the run itself published the commit.
    pub const fn published_in(&self) -> Option<&PrRef> {
        match &self.phase {
            PublicationPhase::Found { pull, .. } => Some(pull),
            PublicationPhase::Push
            | PublicationPhase::Create
            | PublicationPhase::RetryCreate
            | PublicationPhase::BeganIn { .. } => None,
        }
    }

    /// Whether the run is known to have opened the pull request.
    pub const fn opened_it(&self) -> bool {
        match &self.phase {
            PublicationPhase::Found { created, .. } => *created,
            PublicationPhase::Push
            | PublicationPhase::Create
            | PublicationPhase::RetryCreate
            | PublicationPhase::BeganIn { .. } => false,
        }
    }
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
