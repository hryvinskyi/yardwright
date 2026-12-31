//! The side of a program that judges work: the request as it reads it, and the answer as it prints
//! it.

use std::error::Error;
use std::fmt;

use serde::Serialize;
use serde_json::{Value, json};

use crate::check::CheckRequest;
use crate::protocol::{AnswerError, Asking, Operation, VERSION};
use crate::verdict::{Said, Verdict};

/// The request that a program was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    id: String,
    /// What it is to judge.
    pub request: CheckRequest<'static>,
}

/// What a program was given and cannot answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotAsked {
    id: Option<String>,
    code: i64,
    why: String,
}

/// The line that a check prints on its standard output: an answer of JSON-RPC 2.0, of 1 MiB at most and with
/// nothing after it. One with `error` in place of `result` is taken for a failure of the program itself.
#[derive(Serialize)]
#[cfg_attr(
    feature = "schema",
    derive(schemars::JsonSchema),
    schemars(title = "Answer of a check")
)]
pub(crate) struct Answered<'a> {
    /// The version of JSON-RPC.
    jsonrpc: &'static str,
    /// The `id` of the request.
    id: &'a str,
    /// How the work was judged.
    result: Said,
}

impl Asked {
    /// The request in this `line`.
    ///
    /// # Errors
    /// [`NotAsked`] when it is no request to judge work, or is written by a version of the calls
    /// that is not spoken here.
    pub fn read(line: &[u8]) -> Result<Self, NotAsked> {
        let not = |id: Option<&str>, code, why: &dyn fmt::Display| NotAsked {
            id: id.map(str::to_owned),
            code,
            why: why.to_string(),
        };
        let mut asked: Value =
            serde_json::from_slice(line).map_err(|error| not(None, -32700, &error))?;
        let params = asked.get_mut("params").map(Value::take);
        let text = |key| asked.get(key).and_then(Value::as_str);
        let id = text("id");
        let (Some(known), Some(VERSION), Some(method)) = (id, text("jsonrpc"), text("method"))
        else {
            let why = "this is no request of JSON-RPC 2.0 whose id is a text";
            return Err(not(id, -32600, &why));
        };
        if method != Operation::Check.name() {
            let why = "this program judges work, and it was asked for something else";
            return Err(not(id, -32601, &why));
        }
        let request = serde_json::from_value(params.unwrap_or_default());
        let request = request.map_err(|error| not(id, -32602, &error))?;
        Ok(Self {
            id: known.to_owned(),
            request,
        })
    }

    /// The line that answers it with this `verdict`.
    ///
    /// # Errors
    /// [`AnswerError`] when whoever asked would take the line for no answer.
    pub fn answer(&self, verdict: Verdict) -> Result<String, AnswerError> {
        let answered = Answered {
            jsonrpc: VERSION,
            id: &self.id,
            result: verdict.into(),
        };
        let line = serde_json::to_string(&answered).map_err(|_| AnswerError::Unreadable)? + "\n";
        CheckRequest::read(&self.id, line.as_bytes())?;
        Ok(line)
    }
}

impl NotAsked {
    /// The line that says so.
    pub fn answer(&self) -> String {
        let error = json!({ "code": self.code, "message": self.why });
        format!(
            "{}\n",
            json!({ "jsonrpc": VERSION, "id": self.id, "error": error })
        )
    }
}

impl fmt::Display for NotAsked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.why)
    }
}

impl Error for NotAsked {}

#[cfg(test)]
#[path = "asked_tests.rs"]
mod tests;
