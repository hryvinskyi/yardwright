//! The side of a program that is called: the request as it reads it, and the answer as it prints it.

use std::error::Error;
use std::fmt;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::protocol::{AnswerError, Answering, VERSION};

/// The request that a program was given. `R` is what it can be asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked<R> {
    id: String,
    /// What it is to do.
    pub request: R,
}

/// What a program was given and cannot answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotAsked {
    id: Option<String>,
    code: i64,
    why: String,
}

/// The line that a program prints on its standard output: an answer of JSON-RPC 2.0, of 1 MiB at most and with
/// nothing after it. One with `error` in place of `result` is taken for a failure of the program itself.
#[derive(Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub(crate) struct Answered<'a, W> {
    /// The version of JSON-RPC.
    jsonrpc: &'static str,
    /// The `id` of the request.
    id: &'a str,
    /// The answer itself.
    result: W,
}

impl<R: Answering + DeserializeOwned> Asked<R> {
    /// The request in this `line`.
    ///
    /// # Errors
    /// [`NotAsked`] when it asks for something else, or is written by a version of the calls that is not
    /// spoken here.
    pub fn read(line: &[u8]) -> Result<Self, NotAsked> {
        let mut asked: Value =
            serde_json::from_slice(line).map_err(|error| NotAsked::new(None, -32700, &error))?;
        let params = asked.get_mut("params").map(Value::take);
        let text = |key| asked.get(key).and_then(Value::as_str);
        let id = text("id");
        let (Some(known), Some(VERSION), Some(method)) = (id, text("jsonrpc"), text("method"))
        else {
            let why = "this is no request of JSON-RPC 2.0 whose id is a text";
            return Err(NotAsked::new(id, -32600, &why));
        };
        if method != R::OPERATION.name() {
            let does = R::OPERATION;
            let why = format!("this program does a '{does}', and it was asked for something else");
            return Err(NotAsked::new(id, -32601, &why));
        }
        let request = serde_json::from_value(params.unwrap_or_default());
        let request = request.map_err(|error| NotAsked::new(id, -32602, &error))?;
        Ok(Self {
            id: known.to_owned(),
            request,
        })
    }

    /// The line that answers it with this `answer`.
    ///
    /// # Errors
    /// [`AnswerError`] when whoever asked would take the line for no answer.
    pub fn answer(&self, answer: R::Answer) -> Result<String, AnswerError> {
        let answered = Answered {
            jsonrpc: VERSION,
            id: &self.id,
            result: R::written(answer),
        };
        let line = serde_json::to_string(&answered).map_err(|_| AnswerError::Unreadable)? + "\n";
        R::read(&self.id, line.as_bytes())?;
        Ok(line)
    }

    /// That it is not done, and `why`.
    pub fn failed(&self, why: &str) -> NotAsked {
        NotAsked::new(Some(&self.id), -32000, &why)
    }
}

impl NotAsked {
    fn new(id: Option<&str>, code: i64, why: &dyn fmt::Display) -> Self {
        Self {
            id: id.map(str::to_owned),
            code,
            why: why.to_string(),
        }
    }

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
