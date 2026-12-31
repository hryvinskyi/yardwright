//! How a program is called, whatever it is asked: JSON-RPC 2.0, one request and one answer.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Deserializer, Value};
use thiserror::Error;

/// A version of the calls that this side speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct Protocol(u32);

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
}

impl Operation {
    /// Its name in a manifest and in a request.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Check => "check",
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
    /// It is no JSON.
    #[error("its answer is not JSON")]
    Unreadable,
    /// It printed something after its answer.
    #[error("it printed more than one answer")]
    MoreThanOne,
    /// It is JSON, and no answer by the contract.
    #[error("its answer is not one of JSON-RPC 2.0 to a '{0}'")]
    OtherForm(Operation),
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

#[derive(Serialize)]
struct Request<'a, P> {
    jsonrpc: &'static str,
    id: &'a str,
    method: &'static str,
    params: P,
}

/// The request with this `id` to do the `operation`, on a line of its own.
///
/// # Errors
/// What is asked cannot be written as JSON.
pub(crate) fn request(
    id: &str,
    operation: Operation,
    params: impl Serialize,
) -> Result<String, serde_json::Error> {
    let request = Request {
        jsonrpc: "2.0",
        id,
        method: operation.name(),
        params,
    };
    serde_json::to_string(&request).map(|line| line + "\n")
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
    let printed = std::str::from_utf8(printed).map_err(|_| AnswerError::Unreadable)?;
    let mut read = Deserializer::from_str(printed);
    let answer = Value::deserialize(&mut read).map_err(|_| AnswerError::Unreadable)?;
    read.end().map_err(|_| AnswerError::MoreThanOne)?;
    let form = || AnswerError::OtherForm(operation);
    let answer: Response = serde_json::from_value(answer).map_err(|_| form())?;
    if answer.jsonrpc != "2.0" {
        return Err(form());
    }
    match (answer.id, answer.result, answer.error) {
        (Some(other), _, _) if other != id => Err(AnswerError::OtherRequest),
        (_, None, Some(failure)) => Err(AnswerError::Refused(failure.code)),
        (Some(_), Some(result), None) => serde_json::from_value(result).map_err(|_| form()),
        (_, Some(_), _) | (_, None, None) => Err(form()),
    }
}
