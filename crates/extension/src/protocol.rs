//! How a program is called, whatever it is asked: JSON-RPC 2.0, one request and one answer.

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use thiserror::Error;

/// The version of JSON-RPC that a request and its answer name.
pub(crate) const VERSION: &str = "2.0";

/// The longest answer that is read, in bytes.
pub const LONGEST_ANSWER: usize = 1024 * 1024;

/// A version of the calls that this side speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Protocol(
    #[serde(deserialize_with = "spoken")]
    #[cfg_attr(feature = "schema", schemars(with = "u32"))]
    u32,
);

/// The number of a version that this side speaks.
fn spoken<'de, D: Deserializer<'de>>(number: D) -> Result<u32, D::Error> {
    let number = u32::deserialize(number)?;
    if Protocol::SPOKEN.contains(&Protocol(number)) {
        Ok(number)
    } else {
        let why = format!("the version {number} of the calls is not spoken here");
        Err(D::Error::custom(why))
    }
}

impl Protocol {
    /// The versions this side speaks, the newest last.
    pub const SPOKEN: [Self; 1] = [Self(1)];

    /// The newest version that is among the `understood` ones too.
    pub fn shared_with(understood: &BTreeSet<u32>) -> Option<Self> {
        let mut newest_first = Self::SPOKEN.into_iter().rev();
        newest_first.find(|version| understood.contains(&version.0))
    }

    /// Its number.
    pub const fn number(self) -> u32 {
        self.0
    }
}

/// What a program can be asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// To judge work that lies in a folder.
    Check,
    /// To say what a project consists of and which commands judge it.
    Discover,
    /// To publish changes that were joined.
    Publish,
    /// To tell what became of a publication.
    Published,
    /// To make a place ready that commands run in.
    Provide,
    /// To run a command in such a place.
    Execute,
    /// To give such a place up.
    Release,
}

impl Operation {
    /// Its name in a manifest and in a request.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Discover => "discover",
            Self::Publish => "publish",
            Self::Published => "published",
            Self::Provide => "provide",
            Self::Execute => "execute",
            Self::Release => "release",
        }
    }
}

impl fmt::Display for Operation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Why what a program printed is no answer. The words tell nothing of what it printed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AnswerError {
    /// It is longer than an answer is.
    #[error("its answer is longer than {} KiB", LONGEST_ANSWER / 1024)]
    TooLong,
    /// It is no JSON.
    #[error("its answer is not JSON")]
    Unreadable,
    /// It printed something after its answer.
    #[error("it printed more than one answer")]
    MoreThanOne,
    /// It is JSON, and no answer of JSON-RPC to the operation.
    #[error("its answer is not one of JSON-RPC 2.0 to a '{0}'")]
    OtherForm(Operation),
    /// Its result has another form than the contract gives the operation, and in what.
    #[error("the result of its answer has not the form that one to a '{0}' has: {1}")]
    OtherResult(Operation, String),
    /// It answers a request that was not made.
    #[error("its answer is to another request")]
    OtherRequest,
    /// It says itself that it cannot answer, by this code.
    #[error("it answered with the error {0}")]
    Refused(i64),
    /// The answer goes against a rule of the operation.
    #[error("{0}")]
    Rule(&'static str),
}

/// What a program is asked, by one of its operations. The parameters of the request are what it is written
/// as.
pub trait Asking: Serialize {
    /// What the program is asked to do.
    const OPERATION: Operation;

    /// What it answers.
    type Answer;

    /// The request with this `id`, on a line of its own.
    ///
    /// # Errors
    /// It cannot be written as JSON.
    fn line(&self, id: &str) -> Result<String, serde_json::Error> {
        let request = Request {
            jsonrpc: VERSION,
            id,
            method: Self::OPERATION.name(),
            params: self,
        };
        serde_json::to_string(&request).map(|line| line + "\n")
    }

    /// The folders with everything that the request tells of. Whoever is held to what it is given to read
    /// is given these.
    fn reads(&self) -> Vec<&Path> {
        Vec::new()
    }

    /// The answer to the request with this `id` in what a program `printed`.
    ///
    /// # Errors
    /// [`AnswerError`] when that is anything but one answer by the contract.
    fn read(id: &str, printed: &[u8]) -> Result<Self::Answer, AnswerError>;
}

/// What a program that is written with these types answers.
pub trait Answering: Asking {
    /// The result as it is written.
    type Written: Serialize;

    /// This `answer` as it is written.
    fn written(answer: Self::Answer) -> Self::Written;
}

/// The line that a program reads on its standard input: a request of JSON-RPC 2.0. It passes over keys that it
/// does not know, as more of them can be added.
#[derive(Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub(crate) struct Request<'a, P: ?Sized> {
    /// The version of JSON-RPC.
    jsonrpc: &'static str,
    /// What the answer names.
    id: &'a str,
    /// What the program is asked to do.
    method: &'static str,
    /// The request itself.
    params: &'a P,
}

#[derive(Deserialize)]
struct Response {
    jsonrpc: String,
    id: Option<String>,
    result: Option<Value>,
    error: Option<Failure>,
}

#[derive(Deserialize)]
struct Failure {
    code: i64,
}

/// The result in the answer to the request with this `id`, when that is all that was `printed`.
pub(crate) fn answer<R: for<'a> Deserialize<'a>>(
    id: &str,
    operation: Operation,
    printed: &[u8],
) -> Result<R, AnswerError> {
    if printed.len() > LONGEST_ANSWER {
        return Err(AnswerError::TooLong);
    }
    let printed = std::str::from_utf8(printed).map_err(|_| AnswerError::Unreadable)?;
    let mut read = serde_json::Deserializer::from_str(printed);
    let answer = Value::deserialize(&mut read).map_err(|_| AnswerError::Unreadable)?;
    read.end().map_err(|_| AnswerError::MoreThanOne)?;
    let form = || AnswerError::OtherForm(operation);
    let answer: Response = serde_json::from_value(answer).map_err(|_| form())?;
    if answer.jsonrpc != VERSION {
        return Err(form());
    }
    match (answer.id, answer.result, answer.error) {
        (Some(other), _, _) if other != id => Err(AnswerError::OtherRequest),
        (_, None, Some(failure)) => Err(AnswerError::Refused(failure.code)),
        (Some(_), Some(result), None) => serde_json::from_value(result)
            .map_err(|error| AnswerError::OtherResult(operation, unlike::<R>(&error, printed))),
        (_, Some(_), _) | (_, None, None) => Err(form()),
    }
}

/// In what the result of the answer that was `printed` has another form than an `R`, by the `error` of
/// reading it. It tells what is wanted and where, and not what stands there.
fn unlike<R: for<'a> Deserialize<'a>>(error: &serde_json::Error, printed: &str) -> String {
    #[derive(Deserialize)]
    struct Printed<R> {
        result: R,
    }
    let said = error.to_string();
    // A value that was printed stands before the last of these words, and it can hold any others.
    let mut why = match said.rsplit_once(", expected ") {
        Some((_, wanted)) => format!("it wants {wanted}"),
        None if said.starts_with("missing field ") => said,
        None => "it has a value that cannot stand there".to_owned(),
    };
    // Only what is read from the text has a place in it.
    let again = serde_json::from_str::<Printed<R>>(printed).map(|printed| printed.result);
    if let Err(placed) = again
        && placed.line() > 0
    {
        let (line, column) = (placed.line(), placed.column());
        why.push_str(&format!(", at line {line}, column {column}"));
    }
    why
}

/// The `text` that an answer owes, when it is there and not blank; else the `rule` is broken.
pub(crate) fn owed(text: Option<String>, rule: &'static str) -> Result<String, AnswerError> {
    text.filter(|words| !words.trim().is_empty())
        .ok_or(AnswerError::Rule(rule))
}
