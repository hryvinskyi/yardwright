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
    /// What the work is, where the repository lets its pull requests say so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<Account>,
}

impl PublicationTarget {
    /// The title and body: generated text and typed identifiers, and the account of the work where
    /// there is one.
    pub fn text(&self) -> (String, String) {
        let (title, body) = publication_text(
            &self.run,
            &self.head,
            &self.items,
            &self.issues,
            self.checks,
        );
        match &self.account {
            None => (title, body),
            Some(account) => (
                account.title.clone().unwrap_or(title),
                format!("{}{body}", account.text()),
            ),
        }
    }
}

/// What the work is, in the words of its item and its implementer, fit for everybody who can read
/// the repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// The line that names the work, when it can stand as a pull request's title.
    pub title: Option<String>,
    /// What changed and why.
    pub summary: String,
    /// The choices the implementer made where the item left one open.
    pub assumptions: Vec<String>,
    /// The names of the checks that passed.
    pub checks: Vec<String>,
}

impl Account {
    /// The account of the work named `title`. A directory in `private` is this machine's:
    /// it is cut out wherever the texts name a file by its full path. A phrase by which a forge
    /// would close an issue is defused, also where a line break parts it, and so is a name it
    /// would notify.
    pub fn new(
        title: &str,
        summary: &str,
        assumptions: &[String],
        checks: Vec<String>,
        private: &[&str],
    ) -> Self {
        Self {
            title: public_title(title),
            summary: public_text(summary, private),
            assumptions: assumptions
                .iter()
                .map(|assumption| public_text(&on_one_line(assumption), private))
                .filter(|assumption| !assumption.is_empty())
                .collect(),
            checks,
        }
    }

    fn text(&self) -> String {
        let mut text = String::new();
        if !self.summary.is_empty() {
            let _ = writeln!(text, "{}\n", self.summary);
        }
        for (heading, lines) in [
            ("Choices the item left open", &self.assumptions),
            ("Checked", &self.checks),
        ] {
            if !lines.is_empty() {
                let _ = writeln!(text, "## {heading}\n");
                for line in lines {
                    let _ = writeln!(text, "- {line}");
                }
                text.push('\n');
            }
        }
        text.push_str("---\n");
        text
    }
}

fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` as everybody may read it, without the directories in `private`.
fn public_text(text: &str, private: &[&str]) -> String {
    let text = private
        .iter()
        .filter(|dir| !dir.is_empty())
        .fold(text.to_owned(), |text, dir| {
            text.replace(&format!("{}/", dir.trim_end_matches('/')), "")
                .replace(dir, ".")
        });
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        let acts = |line: &str| {
            has_disallowed_commit_text(line)
                || lines
                    .iter()
                    .rfind(|before| !before.trim().is_empty())
                    .is_some_and(|before| has_disallowed_commit_text(&format!("{before} {line}")))
        };
        let line = if acts(line) {
            line.replace('#', "issue ")
        } else {
            line.to_owned()
        };
        if !acts(&line) {
            lines.push(line);
        }
    }
    // A backtick without its pair opens no code, and it can pair with one on another line. Longer
    // runs of them pair only with runs as long.
    let paired = lines
        .iter()
        .all(|line| line.matches('`').count().is_multiple_of(2) && !line.contains("``"));
    lines
        .iter()
        .map(|line| without_mentions(line, paired))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// `line` with nobody notified by it. A forge reads no name inside a code span, which stays as it
/// is where the text's backticks are `paired`.
fn without_mentions(line: &str, paired: bool) -> String {
    line.split('`')
        .enumerate()
        .map(|(at, part)| {
            if at % 2 == 0 || !paired {
                part.replace('@', "@<!-- -->")
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("`")
}

/// The longest first line of a commit made for an item, in characters.
const LONGEST_SUBJECT: usize = 72;

/// `title` as a pull request may carry it, calling nobody by name; none when nothing of it would
/// be left, or it would act on an issue.
fn public_title(title: &str) -> Option<String> {
    let mut before = ' ';
    let title: String = on_one_line(title)
        .chars()
        .filter(|&c| {
            let calls = c == '@' && !before.is_alphanumeric();
            before = c;
            !calls
        })
        .collect();
    (!title.is_empty() && !has_disallowed_commit_text(&title)).then_some(title)
}

/// The line that names the work: what the implementer calls the change, or the item's title when it
/// gave no line that everybody may read. A path from the root of a machine is not such a line.
pub fn work_title<'a>(said: &'a str, item: &'a str) -> &'a str {
    let names_a_place = said.split_whitespace().any(|word| {
        word.trim_start_matches(['`', '"', '\'', '('])
            .starts_with(['/', '~'])
    });
    if names_a_place || public_title(said).is_none() {
        item
    } else {
        said
    }
}

/// The first line of the commit of work on `item`: `title`, cut at a word, where the repository
/// lets its commits say so and the title can stand there.
pub fn work_subject(item: ItemId, title: Option<&str>) -> String {
    let Some(title) = title.and_then(public_title) else {
        return format!("Work item {item}");
    };
    let mut subject = String::new();
    for word in title.split(' ') {
        if subject.chars().count() + word.chars().count() >= LONGEST_SUBJECT {
            break;
        }
        if !subject.is_empty() {
            subject.push(' ');
        }
        subject.push_str(word);
    }
    if subject.is_empty() {
        title.chars().take(LONGEST_SUBJECT).collect()
    } else {
        subject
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
