use std::fmt::Write as _;
use std::ops::Range;

use serde::{Deserialize, Serialize};
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::story::Story;

use crate::RunKey;

mod account;
mod markdown;

pub use account::{Account, Layout, public_story, work_subject, work_title};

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
    message.lines().any(|line| attribution(line).is_some()) || next_closing(message, 0).is_some()
}

/// The two sides of the colon of `line`, when it is a trailer that attributes the work to somebody.
fn attribution(line: &str) -> Option<(&str, &str)> {
    line.split_once(':').filter(|(key, _)| {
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
}

/// `text` with every phrase in it by which a forge would close an issue made harmless: the reference
/// after the closing keyword is told in words, and nothing else changes.
fn without_closings(text: &str) -> String {
    let mut text = text.to_owned();
    let mut from = 0;
    while let Some(closing) = next_closing(&text, from) {
        text.replace_range(closing.reference, &closing.told);
        // The keyword is read again, for what is left of an address can be a reference still. Every
        // turn takes a `#`, a `-` or a `/` out of the text and puts none in.
        from = closing.keyword_at;
    }
    text
}

/// A phrase by which a forge would close an issue.
struct Closing {
    /// Where the closing keyword begins.
    keyword_at: usize,
    /// Where the reference to the issue stands.
    reference: Range<usize>,
    /// The reference in words that a forge does not act on.
    told: String,
}

/// The first closing keyword of `text` after `from` that a reference follows, in the same word after
/// a colon or in the next one, also on a later line.
fn next_closing(text: &str, from: usize) -> Option<Closing> {
    let mut words = words(text, from).peekable();
    while let Some((keyword_at, word)) = words.next() {
        let (keyword, attached) = word.split_once(':').unwrap_or((word, ""));
        if !is_closing_keyword(keyword) {
            continue;
        }
        let (at, reference) = if attached.is_empty() {
            words.peek().copied().unwrap_or_default()
        } else {
            (keyword_at + word.len() - attached.len(), attached)
        };
        if let Some((within, told)) = issue_reference(reference) {
            return Some(Closing {
                keyword_at,
                reference: at + within.start..at + within.end,
                told,
            });
        }
    }
    None
}

/// The words of `text` after `from` without the punctuation around them, and where each begins.
fn words(text: &str, from: usize) -> impl Iterator<Item = (usize, &str)> {
    const AROUND: [char; 14] = [
        ':', ',', '.', ';', '(', ')', '[', ']', '`', '*', '"', '\'', '<', '>',
    ];
    let mut next = from;
    text.get(from..)
        .unwrap_or_default()
        .split_inclusive(char::is_whitespace)
        .filter_map(move |piece| {
            let at = next;
            next += piece.len();
            let token = piece.trim_end();
            let word = token.trim_start_matches(AROUND);
            let begins = at + token.len() - word.len();
            (!token.is_empty()).then(|| (begins, word.trim_end_matches(AROUND)))
        })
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

/// The part of `word` that a forge reads as an issue or a pull request, and the words that say the
/// same without being a reference.
fn issue_reference(word: &str) -> Option<(Range<usize>, String)> {
    issue_here(word)
        .or_else(|| issue_elsewhere(word))
        .or_else(|| issue_by_address(word))
}

/// `#41` or `GH-41`.
fn issue_here(word: &str) -> Option<(Range<usize>, String)> {
    let number = match word.strip_prefix('#') {
        Some(after) => digits(after),
        None => word
            .split_at_checked(3)
            .filter(|(sign, _)| sign.eq_ignore_ascii_case("gh-"))
            .and_then(|(_, after)| whole_number(after)),
    }?;
    let sign = word.find(number)?;
    Some((0..sign + number.len(), format!("issue {number}")))
}

/// `acme/widgets#7`.
fn issue_elsewhere(word: &str) -> Option<(Range<usize>, String)> {
    let (repository, after) = word.split_once('#')?;
    let number = whole_number(after)?;
    let end = repository.len() + 1 + number.len();
    PrRef::parse(word.get(..end)?).ok()?;
    Some((0..end, format!("issue {number} of {repository}")))
}

/// The address of an issue or of a pull request. One that names no number of a repository is told
/// without its host, for that makes it an address.
fn issue_by_address(word: &str) -> Option<(Range<usize>, String)> {
    const HOST: &str = "github.com/";
    let lower = word.to_ascii_lowercase();
    if !lower.contains("/issues/") && !lower.contains("/pull/") {
        return None;
    }
    let host = lower.find(HOST)?;
    let path_at = host + HOST.len();
    let before = lower
        .get(..host)?
        .trim_end_matches(|c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
    let start = before
        .strip_suffix("https://")
        .or_else(|| before.strip_suffix("http://"))
        .unwrap_or(before)
        .len();
    let (end, told) = word.get(path_at..).and_then(issue_at).unwrap_or_default();
    Some((start..path_at + end, told))
}

/// Where the path of an address that begins `acme/widgets/issues/42` ends, and what it names.
fn issue_at(path: &str) -> Option<(usize, String)> {
    let mut parts = path.splitn(4, '/');
    let (owner, name, kind, rest) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let (_, thing) = [("issues", "issue"), ("pull", "pull request")]
        .into_iter()
        .find(|(segment, _)| kind.eq_ignore_ascii_case(segment))?;
    let number = whole_number(rest)?;
    PrRef::parse(&format!("{owner}/{name}#{number}")).ok()?;
    let after = rest.get(number.len()..)?;
    let more = if after.starts_with(['/', '?', '#']) {
        after
            .find(['(', ')', '[', ']', '<', '>', '"', '\'', '`', ','])
            .unwrap_or(after.len())
    } else {
        0
    };
    let end = path.len() - after.len() + more;
    Some((end, format!("{thing} {number} of {owner}/{name}")))
}

/// The digits that `text` begins with.
fn digits(text: &str) -> Option<&str> {
    let after = text.trim_start_matches(|c: char| c.is_ascii_digit());
    text.get(..text.len() - after.len())
        .filter(|number| !number.is_empty())
}

/// The number that `text` begins with, where no letter goes on with it.
fn whole_number(text: &str) -> Option<&str> {
    let number = digits(text)?;
    let after = text.strip_prefix(number)?;
    let goes_on = after.starts_with(|c: char| c.is_alphanumeric() || c == '_');
    (!goes_on).then_some(number)
}
