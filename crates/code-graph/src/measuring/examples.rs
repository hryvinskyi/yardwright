//! Questions to the code of one commit, each with the answer that a person read in the source.

#[cfg(test)]
#[path = "examples_tests.rs"]
mod tests;

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use yw_code_model::digest::Digest;
use yw_code_model::names::RelativePath;
use yw_code_model::place::Place;
use yw_code_model::snapshot::Revision;

use crate::place::place_in;

/// What stands before the digest of an address that is not written out.
const DIGEST: &str = "sha256:";

/// Labelled questions to one commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Examples {
    /// The commit that the labels are of.
    pub revision: Revision,
    /// The questions, each with an id of its own.
    pub questions: Vec<Example>,
}

/// A question with its right answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Example {
    /// Its name in a report.
    pub id: String,
    /// The question, as it is given to the graph.
    pub query: String,
    /// What is compared of the answer.
    pub asks: Asks,
    /// The definitions that belong to the answer.
    pub expected: Vec<Expected>,
    /// The definitions that are right to tell and right to leave out.
    pub tolerated: Vec<Named>,
    /// What decides the answer, for a person who doubts it. No number rests on it.
    pub why: String,
}

/// What a question is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asks {
    /// What stands around a definition.
    Around(Around),
    /// Which types a value may have at a place.
    Type(RelativePath, Place),
    /// Which definition the words mean.
    Search,
}

/// What of all that stands around a definition is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "asks", content = "relation", rename_all = "snake_case")]
pub enum Around {
    /// Who uses it.
    UsedBy(Kind),
    /// What it uses.
    Uses(Kind),
    /// What may run in its place.
    Implementations,
}

/// Which uses count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Calls, and what may be one.
    Calls,
    /// Uses that call nothing.
    References,
}

/// A definition that belongs to an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expected {
    /// The definition.
    pub definition: Named,
    /// Whether the code alone proves it. It says nothing of what a graph finds out.
    pub proven: bool,
}

/// A definition as a label names it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Named {
    /// `path#qualified`, as answers write it.
    Address(String),
    /// The SHA-256 of that text, for an address that must not stand in the file itself.
    Digest(Digest),
}

/// Why a file of examples is not read.
#[derive(Debug, Error)]
pub enum ExamplesError {
    /// It is no list of questions to a commit.
    #[error("The examples cannot be read: {0}.")]
    Unreadable(#[source] serde_json::Error),
    /// A question has no id to name it by.
    #[error("Question {0} of the examples has no id.")]
    NoId(usize),
    /// Two questions could not be told apart in a report.
    #[error("Two questions of the examples have the id {0}.")]
    SameId(String),
    /// A question has a field that nobody knows, or lacks one.
    #[error("The question {id} cannot be read: {reason}.")]
    Question {
        /// The question.
        id: String,
        /// What is wrong with it.
        #[source]
        reason: serde_json::Error,
    },
    /// Who uses a definition, and what it uses, is asked of calls or of other uses.
    #[error("The question {0} needs a relation: calls or references.")]
    NoRelation(String),
    /// The relation would be passed over.
    #[error("The question {0} has a relation, and what it asks has none.")]
    NeedlessRelation(String),
    /// The type of a value is asked at a place.
    #[error("The question {0} asks for a type and has to name a place, as in src/lib.rs:12:5.")]
    NoPlace(String),
    /// A label that no definition can have would count as missed for ever.
    #[error("The question {id} names {text}, which is no path#name.")]
    NoDefinition {
        /// The question.
        id: String,
        /// What it names.
        text: String,
    },
    /// A definition that is counted twice is found once.
    #[error("The question {id} names {text} twice.")]
    NamedTwice {
        /// The question.
        id: String,
        /// What it names.
        text: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenExamples {
    revision: Revision,
    questions: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenExample {
    id: String,
    query: String,
    asks: WrittenAsks,
    relation: Option<Kind>,
    expected: Vec<WrittenExpected>,
    #[serde(default)]
    tolerated: Vec<String>,
    #[serde(default)]
    why: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WrittenAsks {
    UsedBy,
    Uses,
    Implementations,
    Type,
    Search,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenExpected {
    definition: String,
    proven: bool,
}

impl Examples {
    /// Reads the text of a file of examples.
    ///
    /// # Errors
    /// [`ExamplesError`] with the first question that would not be measured as it is written.
    pub fn parse(text: &str) -> Result<Self, ExamplesError> {
        let written: WrittenExamples =
            serde_json::from_str(text).map_err(ExamplesError::Unreadable)?;
        let mut ids = BTreeSet::new();
        let mut questions = Vec::new();
        for (number, question) in (1..).zip(written.questions) {
            let id = question.get("id").and_then(Value::as_str);
            let id = id.ok_or(ExamplesError::NoId(number))?.to_owned();
            if !ids.insert(id.clone()) {
                return Err(ExamplesError::SameId(id));
            }
            let written = serde_json::from_value(question)
                .map_err(|reason| ExamplesError::Question { id, reason })?;
            questions.push(Example::of(written)?);
        }
        Ok(Self {
            revision: written.revision,
            questions,
        })
    }
}

impl Example {
    /// The place whose type is asked for; none when something else is asked.
    pub const fn place(&self) -> Option<(&RelativePath, Place)> {
        match &self.asks {
            Asks::Type(path, place) => Some((path, *place)),
            Asks::Around(_) | Asks::Search => None,
        }
    }

    fn of(written: WrittenExample) -> Result<Self, ExamplesError> {
        let id = written.id;
        let asks = match (written.asks, written.relation) {
            (WrittenAsks::UsedBy, Some(kind)) => Asks::Around(Around::UsedBy(kind)),
            (WrittenAsks::Uses, Some(kind)) => Asks::Around(Around::Uses(kind)),
            (WrittenAsks::UsedBy | WrittenAsks::Uses, None) => {
                return Err(ExamplesError::NoRelation(id));
            }
            (WrittenAsks::Implementations, None) => Asks::Around(Around::Implementations),
            (WrittenAsks::Type, None) => {
                let Some((path, place)) = place_in(&written.query) else {
                    return Err(ExamplesError::NoPlace(id));
                };
                Asks::Type(path, place)
            }
            (WrittenAsks::Search, None) => Asks::Search,
            (WrittenAsks::Implementations | WrittenAsks::Type | WrittenAsks::Search, Some(_)) => {
                return Err(ExamplesError::NeedlessRelation(id));
            }
        };
        let mut seen = BTreeSet::new();
        let mut named = |text: String| {
            let Some(definition) = Named::parse(&text) else {
                let id = id.clone();
                return Err(ExamplesError::NoDefinition { id, text });
            };
            if !seen.insert(definition.clone()) {
                let id = id.clone();
                return Err(ExamplesError::NamedTwice { id, text });
            }
            Ok(definition)
        };
        let mut expected = Vec::new();
        for one in written.expected {
            expected.push(Expected {
                definition: named(one.definition)?,
                proven: one.proven,
            });
        }
        let tolerated = written.tolerated.into_iter().map(&mut named);
        let tolerated = tolerated.collect::<Result<_, _>>()?;
        Ok(Self {
            id,
            query: written.query,
            asks,
            expected,
            tolerated,
            why: written.why,
        })
    }
}

impl Named {
    fn parse(text: &str) -> Option<Self> {
        if let Some(digits) = text.strip_prefix(DIGEST) {
            return Digest::parse(digits).ok().map(Self::Digest);
        }
        let (path, name) = text.split_once('#')?;
        let is_address = !path.is_empty() && !name.is_empty();
        is_address.then(|| Self::Address(text.to_owned()))
    }

    /// Whether it is the definition of this address.
    pub fn is(&self, address: &str) -> bool {
        match self {
            Self::Address(own) => own == address,
            Self::Digest(digest) => *digest == Digest::of(address.as_bytes()),
        }
    }
}

impl fmt::Display for Named {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address(address) => f.write_str(address),
            Self::Digest(digest) => write!(f, "{DIGEST}{digest}"),
        }
    }
}
