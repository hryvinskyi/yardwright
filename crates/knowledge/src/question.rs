//! What is asked.

use thiserror::Error;

/// In how many ways a question may be put at once.
pub const MOST_PHRASINGS: usize = 8;

/// The longest way to put it, in characters.
const LONGEST: usize = 500;

/// A question, put in one way or in several.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question(String);

/// Why something is no question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum QuestionError {
    /// It is put in no way, or in too many.
    #[error("ask in 1 to {MOST_PHRASINGS} ways")]
    Count,
    /// One of them is empty or too long.
    #[error("each way to ask has 1 to {LONGEST} characters")]
    Length,
}

impl Question {
    /// The question that is put in these ways. All of them are looked for together: each adds its words, and
    /// what they mean on the whole is found.
    ///
    /// # Errors
    /// [`QuestionError`] for what is no question.
    pub fn parse(ways: &[String]) -> Result<Self, QuestionError> {
        if ways.is_empty() || ways.len() > MOST_PHRASINGS {
            return Err(QuestionError::Count);
        }
        let ways: Vec<&str> = ways.iter().map(|way| way.trim()).collect();
        let fits = |way: &&str| !way.is_empty() && way.chars().count() <= LONGEST;
        if !ways.iter().all(fits) {
            return Err(QuestionError::Length);
        }
        Ok(Self(ways.join(" ")))
    }

    pub(crate) fn text(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::{Question, QuestionError};

    #[test]
    fn a_question_is_put_in_one_to_eight_ways_of_at_most_500_characters() {
        let ways = |way: &str, count| vec![way.to_owned(); count];
        let long = "ї".repeat(500);
        assert_eq!(Question::parse(&ways(" a ", 2)).unwrap().text(), "a a");
        assert!(Question::parse(&ways(&long, 8)).is_ok());
        for (asked, error) in [
            (ways("a", 0), QuestionError::Count),
            (ways("a", 9), QuestionError::Count),
            (ways(" ", 1), QuestionError::Length),
            (ways(&format!("{long}ї"), 1), QuestionError::Length),
        ] {
            assert_eq!(Question::parse(&asked), Err(error));
        }
    }
}
