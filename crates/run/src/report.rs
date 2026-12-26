//! What an implementer says at the end of its work, as its program writes it: one JSON object, the
//! same for every program. It either did the work, with the choices it made where the item left
//! one open, or it asks the person who runs it what no reasonable choice can settle.

use serde::Deserialize;
use thiserror::Error;

use yw_domain::run::questions::{Question, Questions, QuestionsError};

use crate::agent::Said;

/// The JSON schema an implementer's closing answer is asked to meet. Every property is required and
/// none may be added, which is what a provider that enforces schemas takes. `why` and `changes` have
/// no limit here: a long one is shortened where it is shown, and costs no answer.
pub const IMPLEMENT_SCHEMA: &str = r#"{"type":"object","additionalProperties":false,"required":["title","why","changes","summary","assumptions","questions","reply"],"properties":{"title":{"type":"string"},"why":{"type":"string"},"changes":{"type":"array","items":{"type":"string"}},"summary":{"type":"string"},"assumptions":{"type":"array","items":{"type":"string"}},"questions":{"type":"array","maxItems":5,"items":{"type":"object","additionalProperties":false,"required":["question","choices"],"properties":{"question":{"type":"string","maxLength":300},"choices":{"type":"array","maxItems":4,"items":{"type":"string","maxLength":100}}}}},"reply":{"type":"string"}}}"#;

/// The work an implementer did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    /// The whole change in one line, as a commit names it. Empty when the program gave none.
    pub title: String,
    /// Why the change is made, in a sentence or two. Empty when the program gave none.
    pub why: String,
    /// What a person who uses the project gets from it, one thing each. Empty when the program named
    /// none.
    pub changes: Vec<String>,
    /// What the change does and why, for a reader of the repository.
    pub summary: String,
    /// Each choice it made where the item left one open.
    pub assumptions: Vec<String>,
    /// What only those who run the work need to know. Empty when the program gave none.
    pub reply: String,
}

impl Report {
    /// Whether it names the file at `path`, by the whole of its path in the repository.
    pub fn names(&self, path: &str) -> bool {
        self.assumptions
            .iter()
            .chain([&self.summary, &self.reply])
            .any(|text| {
                text.match_indices(path).any(|(at, _)| {
                    let before = text.get(..at).and_then(|text| text.chars().next_back());
                    let mut after = text.get(at + path.len()..).unwrap_or_default().chars();
                    // A full stop after a path ends the sentence, unless more of a name follows it.
                    let goes_on = match after.next() {
                        Some('.') => after.next().is_some_and(is_of_a_path),
                        next => next.is_some_and(is_of_a_path),
                    };
                    !goes_on && !before.is_some_and(|before| before == '.' || is_of_a_path(before))
                })
            })
    }
}

fn is_of_a_path(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '/' | '_' | '-')
}

/// Why a text is not an implementer's closing answer.
#[derive(Debug, Error)]
pub enum ReportUnreadable {
    /// It is not the JSON object asked for.
    #[error("the closing answer is not in the form asked for: {0}")]
    Form(#[from] serde_json::Error),
    /// Its questions cannot be put to a person.
    #[error("the closing answer asks what cannot be put to a person: {0}")]
    Questions(#[from] QuestionsError),
}

#[derive(Deserialize)]
struct Written {
    #[serde(default)]
    title: String,
    #[serde(default)]
    why: String,
    #[serde(default)]
    changes: Vec<String>,
    summary: String,
    assumptions: Vec<String>,
    questions: Vec<Question>,
    #[serde(default)]
    reply: String,
}

/// Reads an implementer's closing answer: [`Said::Asked`] when it asks anything, else
/// [`Said::Done`] with the changes and the assumptions that say something.
///
/// # Errors
/// [`ReportUnreadable`] for a text that is no such answer; it is never taken for work done.
pub fn read_report(text: &str) -> Result<Said, ReportUnreadable> {
    let written: Written = serde_json::from_str(text)?;
    if !written.questions.is_empty() {
        return Ok(Said::Asked(Questions::new(written.questions)?));
    }
    Ok(Said::Done(Report {
        title: written.title.trim().to_owned(),
        why: written.why.trim().to_owned(),
        changes: saying_something(&written.changes),
        summary: written.summary.trim().to_owned(),
        reply: written.reply.trim().to_owned(),
        assumptions: saying_something(&written.assumptions),
    }))
}

/// The entries of `list` that are not blank, without the space around them.
fn saying_something(list: &[String]) -> Vec<String> {
    list.iter()
        .map(|entry| entry.trim())
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect()
}
