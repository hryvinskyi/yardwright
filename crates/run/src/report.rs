//! What an implementer says at the end of its work, as its program writes it: one JSON object, the
//! same for every program. It either did the work, with the choices it made where the item left
//! one open, or it asks the person who runs it what no reasonable choice can settle.

use serde::Deserialize;
use thiserror::Error;

use yw_domain::run::questions::{Question, Questions, QuestionsError};

use crate::agent::Said;

/// The JSON schema an implementer's closing answer is asked to meet. Every property is required and
/// none may be added, which is what a provider that enforces schemas takes. `why`, `changes`, `views`
/// and `no_views` have no limit here: what is too long is shortened where it is shown, and costs no
/// answer. The schema is the same for every run, so it says itself when there are no views or
/// outcomes to name.
pub const IMPLEMENT_SCHEMA: &str = r#"{"type":"object","additionalProperties":false,"required":["title","why","changes","summary","assumptions","questions","reply","views","no_views","outcome"],"properties":{"title":{"type":"string"},"why":{"type":"string"},"changes":{"type":"array","items":{"type":"string"}},"summary":{"type":"string"},"assumptions":{"type":"array","items":{"type":"string"}},"questions":{"type":"array","maxItems":5,"items":{"type":"object","additionalProperties":false,"required":["question","choices"],"properties":{"question":{"type":"string","maxLength":300},"choices":{"type":"array","maxItems":4,"items":{"type":"string","maxLength":100}}}}},"reply":{"type":"string"},"views":{"type":"array","description":"The views that show the change. Leave it empty when the work names no list of pictures.","items":{"type":"object","additionalProperties":false,"required":["name","caption"],"properties":{"name":{"type":"string"},"caption":{"type":"string"}}}},"no_views":{"type":"string","description":"Why no view shows the change. Leave it empty when the work names no list of pictures."},"outcome":{"type":"string","description":"The one of the outcomes named in this step that the answer comes to. Leave it empty when the step names none."}}}"#;

/// A view that an implementer names as what shows its work, in its own words.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct NamedView {
    /// The name it gave; nobody checked yet that there is such a view.
    pub name: String,
    /// What to look at. Empty when the program gave no words.
    #[serde(default)]
    pub caption: String,
}

impl NamedView {
    /// The view without the space around its words.
    fn trimmed(self) -> Self {
        Self {
            name: self.name.trim().to_owned(),
            caption: self.caption.trim().to_owned(),
        }
    }
}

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
    /// The views that show the change, in its order. Empty when the program named none.
    pub views: Vec<NamedView>,
    /// Why there is nothing to see of the change. Empty when the program gave no reason.
    pub no_views: String,
    /// What the answer comes to, in the word it gave; nobody checked yet that the step has such an outcome.
    /// Empty when it named none.
    pub outcome: String,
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
    #[serde(default)]
    views: Vec<NamedView>,
    #[serde(default)]
    no_views: String,
    #[serde(default)]
    outcome: String,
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
        views: written.views.into_iter().map(NamedView::trimmed).collect(),
        no_views: written.no_views.trim().to_owned(),
        outcome: written.outcome.trim().to_owned(),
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
