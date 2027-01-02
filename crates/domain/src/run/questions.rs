//! What the agent of a run asks the person who runs it, and the text that carries it to them: each
//! question on a numbered line, and under it, each on a line of its own, the answers it offers to
//! choose from.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::RunKey;
use super::pipeline::{PipelineName, StepOutcome};
use crate::text::{has_control, hides_or_breaks};

/// What the answers to choose from are told apart by, in their order.
const LETTERS: [char; Question::MOST_CHOICES] = ['a', 'b', 'c', 'd'];

/// What a line with an answer to choose from begins with. No question begins so.
const UNDER: &str = "   ";

/// What stands before the number of the turn at the end of a note.
const TURN: &str = "\n\nQuestion turn ";

/// What a note says before and after the questions of `run`.
fn around(run: &str) -> (String, String) {
    (
        format!("Run {run} asks:\n"),
        format!("\nAnswer with: yw run answer {run} \"<your answer>\""),
    )
}

/// One question, with the answers it offers to choose from, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Written", into = "Written")]
pub struct Question {
    text: String,
    choices: Vec<String>,
}

/// A question as an agent and a journal write it: its text alone when it offers nothing.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Written {
    Alone(String),
    Offering {
        question: String,
        choices: Vec<String>,
    },
}

impl Question {
    /// The most characters of a question.
    pub const LONGEST: usize = 300;

    /// The most answers one offers to choose from.
    pub const MOST_CHOICES: usize = 4;

    /// The most characters of an answer to choose from.
    pub const LONGEST_CHOICE: usize = 100;

    /// A question that offers `choices`. It offers none of them unless they are at most
    /// [`Self::MOST_CHOICES`] different lines of 1 to [`Self::LONGEST_CHOICE`] characters: it can be
    /// answered in words all the same.
    pub fn offering(text: &str, choices: &[String]) -> Self {
        let choices: Vec<String> = choices.iter().map(|one| one.trim().to_owned()).collect();
        let fits = |one: &String| {
            !one.is_empty() && one.chars().count() <= Self::LONGEST_CHOICE && is_one_line(one)
        };
        let differ = choices.iter().collect::<BTreeSet<_>>().len() == choices.len();
        let offers = choices.len() <= Self::MOST_CHOICES && differ && choices.iter().all(fits);
        Self {
            text: text.trim().to_owned(),
            choices: if offers { choices } else { Vec::new() },
        }
    }

    /// What it asks.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The answers it offers to choose from.
    pub fn choices(&self) -> &[String] {
        &self.choices
    }
}

fn is_one_line(text: &str) -> bool {
    !has_control(text) && !text.chars().any(hides_or_breaks)
}

impl From<String> for Question {
    fn from(text: String) -> Self {
        Self::offering(&text, &[])
    }
}

impl From<Written> for Question {
    fn from(written: Written) -> Self {
        match written {
            Written::Alone(text) => text.into(),
            Written::Offering { question, choices } => Self::offering(&question, &choices),
        }
    }
}

impl From<Question> for Written {
    fn from(question: Question) -> Self {
        let Question { text, choices } = question;
        if choices.is_empty() {
            Self::Alone(text)
        } else {
            Self::Offering {
                question: text,
                choices,
            }
        }
    }
}

/// Its text, and under it each answer to choose from.
impl fmt::Display for Question {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)?;
        for (letter, choice) in LETTERS.iter().zip(&self.choices) {
            write!(f, "\n{UNDER}{letter}) {choice}")?;
        }
        Ok(())
    }
}

/// What an agent asks at a time: one to five questions of one to 300 characters. The last ones offer
/// no answers to choose from where one note could not hold them all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Questions(Vec<Question>);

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
    /// One is empty or longer than [`Question::LONGEST`] characters.
    #[error("a question is 1 to {} characters", Question::LONGEST)]
    Length,
    /// Questions must fit on a single line of the note.
    #[error("a question must be one line without control characters")]
    InvalidLine,
}

impl Questions {
    /// The most questions asked at a time.
    pub const MOST: usize = 5;

    /// The most characters of their text, which leaves room in a note for the words around it.
    pub const LONGEST: usize = 1800;

    /// The questions, in the order asked.
    ///
    /// # Errors
    /// [`QuestionsError`] when they break the rules above.
    pub fn new(questions: Vec<impl Into<Question>>) -> Result<Self, QuestionsError> {
        let questions: Vec<Question> = questions.into_iter().map(Into::into).collect();
        let breaks = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
        if questions.iter().any(|one| one.text.contains(breaks)) {
            return Err(QuestionsError::InvalidLine);
        }
        Self::from_journal(questions)
    }

    fn from_journal(questions: Vec<Question>) -> Result<Self, QuestionsError> {
        if questions.is_empty() || questions.len() > Self::MOST {
            return Err(QuestionsError::Count);
        }
        let fits = |one: &Question| (1..=Question::LONGEST).contains(&one.text.chars().count());
        if !questions.iter().all(fits) {
            return Err(QuestionsError::Length);
        }
        let mut asked = Self(questions);
        while asked.to_string().chars().count() > Self::LONGEST
            && let Some(last) = asked.0.iter_mut().rfind(|one| !one.choices.is_empty())
        {
            last.choices.clear();
        }
        Ok(asked)
    }

    /// Whether what the step `step` says is approved: one question, which offers consent alone. It
    /// says where the answer of the step is, because it is also read away from the item.
    pub fn approval(step: &PipelineName) -> Self {
        Self(vec![Question {
            text: format!("Approve what step `{step}` says? Its answer is a note on this item."),
            choices: vec!["Approve".to_owned()],
        }])
    }

    /// The `question` that decides what follows the answer of the step `step`, with its `outcomes` to choose
    /// from. Like [`Self::approval`] it says where that answer is.
    pub fn decision(step: &PipelineName, question: &str, outcomes: &[StepOutcome]) -> Self {
        let text = format!(
            "{} The answer of step `{step}` is a note on this item.",
            question.trim()
        );
        let choices = outcomes.iter().map(ToString::to_string).collect();
        Self(vec![Question { text, choices }])
    }

    /// The questions with each text and each choice as `change` makes it.
    ///
    /// # Errors
    /// [`QuestionsError`] when what it makes breaks the rules above.
    pub fn changed(&self, change: impl Fn(&str) -> String) -> Result<Self, QuestionsError> {
        let changed = self.0.iter().map(|one| {
            let choices: Vec<String> = one.choices.iter().map(|choice| change(choice)).collect();
            Question::offering(&change(&one.text), &choices)
        });
        Self::new(changed.collect())
    }

    /// The questions, in the order asked.
    pub fn all(&self) -> &[Question] {
        &self.0
    }

    /// The note that puts them on an item as the turn `turn` of `run`.
    pub fn note(&self, run: &RunKey, turn: u32) -> String {
        let (begins, hint) = around(run.as_str());
        format!("{begins}{self}{hint}{TURN}{turn}.")
    }

    /// What the note `text` of [`Questions::note`] asks in the name of `run`, and as which turn of
    /// it, which an older client does not name; nothing for any other text.
    pub fn asked<'a>(run: &str, text: &'a str) -> Option<(&'a str, Option<u32>)> {
        let (begins, hint) = around(run);
        let (asked, end) = text.strip_prefix(&begins)?.rsplit_once(&hint)?;
        let turn = match end {
            "" => None,
            end => Some(end.strip_prefix(TURN)?.strip_suffix('.')?.parse().ok()?),
        };
        Some((asked, turn))
    }

    /// The questions that `text` holds as [`fmt::Display`] writes them; nothing for any other text.
    pub fn read(text: &str) -> Option<Self> {
        let mut found: Vec<(&str, Vec<String>)> = Vec::new();
        for line in text.trim_end().lines() {
            let next = found.len() + 1;
            match (line.strip_prefix(UNDER), found.last_mut()) {
                (Some(choice), Some((_, choices))) => {
                    let choice = choice.strip_prefix(LETTERS)?.strip_prefix(") ")?;
                    choices.push(choice.to_owned());
                }
                _ => {
                    let question = line.strip_prefix(&format!("{next}. "))?;
                    found.push((question, Vec::new()));
                }
            }
        }
        let read = Self::new(
            found
                .iter()
                .map(|(question, choices)| Question::offering(question, choices))
                .collect(),
        );
        // Whatever reads otherwise than it was written is no text of these.
        read.ok()
            .filter(|read| read.to_string().trim_end() == text.trim_end())
    }

    /// Whether one of them offers answers to choose from.
    pub fn offer(&self) -> bool {
        self.0.iter().any(|one| !one.choices.is_empty())
    }

    /// Whether only words answer one of them.
    pub fn need_words(&self) -> bool {
        self.0.iter().any(|one| one.choices.is_empty())
    }

    /// The answer made of the choices taken, by the number of the question and of the choice, both
    /// counted from one, and of the person's own words. Nothing when a question is left without
    /// either, or a number stands for nothing here.
    pub fn answered(&self, taken: &BTreeMap<usize, usize>, words: &str) -> Option<String> {
        let words = words.trim();
        let mut answer = String::new();
        for (number, question) in (1..).zip(&self.0) {
            match taken.get(&number) {
                Some(choice) => {
                    let choice = question.choices.get(choice.checked_sub(1)?)?;
                    let _ = writeln!(answer, "{number}. {choice}");
                }
                None if words.is_empty() => return None,
                None => {}
            }
        }
        if taken
            .keys()
            .any(|number| *number == 0 || *number > self.0.len())
        {
            return None;
        }
        Some(format!("{answer}\n{words}").trim().to_owned())
    }

    /// The choice that `answer` consists of when it says nothing beside it, for a single question: its
    /// text, its letter or both, each with the number of the question or without it, in any case. An
    /// answer that could mean two of the choices is none of them.
    pub fn taken_alone(&self, answer: &str) -> Option<&str> {
        let [question] = self.0.as_slice() else {
            return None;
        };
        let answer = answer.trim().to_lowercase();
        let unnumbered = answer.strip_prefix("1. ").unwrap_or(&answer);
        let mut meant = LETTERS
            .iter()
            .zip(&question.choices)
            .filter(|(letter, choice)| {
                let choice = choice.to_lowercase();
                [
                    format!("{letter}"),
                    format!("{letter})"),
                    format!("{letter}) {choice}"),
                    choice,
                ]
                .iter()
                .any(|form| *form == answer || form == unnumbered)
            })
            .map(|(_, choice)| choice.as_str());
        let choice = meant.next()?;
        meant.next().is_none().then_some(choice)
    }
}

/// Each on a numbered line, as [`Questions::read`] reads them.
impl fmt::Display for Questions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (number, question) in (1..).zip(&self.0) {
            writeln!(f, "{number}. {question}")?;
        }
        Ok(())
    }
}
