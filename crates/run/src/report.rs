//! What an implementer says at the end of its work, as its program writes it: one JSON object, the
//! same for every program. It either did the work, with the choices it made where the item left
//! one open, or it asks the person who runs it what no reasonable choice can settle.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::agent::Said;

/// The JSON schema an implementer's closing answer is asked to meet. Every property is required and
/// none may be added, which is what a provider that enforces schemas takes.
pub const IMPLEMENT_SCHEMA: &str = r#"{"type":"object","additionalProperties":false,"required":["title","summary","assumptions","questions","reply"],"properties":{"title":{"type":"string"},"summary":{"type":"string"},"assumptions":{"type":"array","items":{"type":"string"}},"questions":{"type":"array","maxItems":5,"items":{"type":"string","maxLength":300}},"reply":{"type":"string"}}}"#;

/// The work an implementer did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    /// The whole change in one line, as a commit names it. Empty when the program gave none.
    pub title: String,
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

/// What an implementer asks the person who runs it: one to five questions of one to 300 characters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(into = "Vec<String>")]
pub struct Questions(Vec<String>);

impl<'de> Deserialize<'de> for Questions {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Older journals can contain line breaks. Keep the text used in the original item note.
        Self::from_journal(Vec::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

/// Why questions cannot be put to a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum QuestionsError {
    /// None, or more than [`Questions::MOST`].
    #[error("an agent asks one to {} questions at a time", Questions::MOST)]
    Count,
    /// One is empty or longer than [`Questions::LONGEST`] characters.
    #[error("a question is 1 to {} characters", Questions::LONGEST)]
    Length,
    /// Questions must fit on a single line of the note.
    #[error("a question must be one line without control characters")]
    InvalidLine,
}

impl Questions {
    /// The most questions asked at a time.
    pub const MOST: usize = 5;

    /// The most characters of one question.
    pub const LONGEST: usize = 300;

    /// The questions, each trimmed.
    ///
    /// # Errors
    /// [`QuestionsError`] when they break the rules above.
    pub fn new(questions: Vec<String>) -> Result<Self, QuestionsError> {
        if questions.iter().any(|q| {
            q.chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        }) {
            return Err(QuestionsError::InvalidLine);
        }
        Self::from_journal(questions)
    }

    fn from_journal(questions: Vec<String>) -> Result<Self, QuestionsError> {
        if questions.is_empty() || questions.len() > Self::MOST {
            return Err(QuestionsError::Count);
        }
        let questions: Vec<String> = questions
            .iter()
            .map(|question| question.trim().to_owned())
            .collect();
        if questions
            .iter()
            .any(|question| question.is_empty() || question.chars().count() > Self::LONGEST)
        {
            return Err(QuestionsError::Length);
        }
        Ok(Self(questions))
    }

    /// The questions, in the order asked.
    pub fn all(&self) -> &[String] {
        &self.0
    }
}

impl TryFrom<Vec<String>> for Questions {
    type Error = QuestionsError;

    fn try_from(questions: Vec<String>) -> Result<Self, Self::Error> {
        Self::new(questions)
    }
}

impl From<Questions> for Vec<String> {
    fn from(questions: Questions) -> Self {
        questions.0
    }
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
    summary: String,
    assumptions: Vec<String>,
    questions: Vec<String>,
    #[serde(default)]
    reply: String,
}

/// Reads an implementer's closing answer: [`Said::Asked`] when it asks anything, else
/// [`Said::Done`] with the assumptions that say something.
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
        summary: written.summary.trim().to_owned(),
        reply: written.reply.trim().to_owned(),
        assumptions: written
            .assumptions
            .iter()
            .map(|assumption| assumption.trim())
            .filter(|assumption| !assumption.is_empty())
            .map(str::to_owned)
            .collect(),
    }))
}
