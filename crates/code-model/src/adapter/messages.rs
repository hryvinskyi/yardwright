//! The messages of the contract, and the frame that JSON-RPC gives them.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use super::{Operation, PROTOCOL};
use crate::digest::Digest;
use crate::facts::FileFacts;
use crate::names::{AdapterId, Language, RelativePath};
use crate::place::{Encoding, Place, Span};
use crate::snapshot::{Layer, Revision};

/// The version of JSON-RPC.
const JSON_RPC: &str = "2.0";

/// The codes of errors that the contract adds to those of JSON-RPC.
pub mod faults {
    /// The program is still at work on its index. JSON-RPC leaves the numbers from here on to servers.
    pub const NOT_READY: i64 = -32_001;
    /// It does not do what was asked.
    pub const UNSUPPORTED: i64 = -32_002;
    /// It knows another revision than the one that was asked about.
    pub const OTHER_REVISION: i64 = -32_003;
    /// JSON-RPC: there is no such method.
    pub const NO_SUCH_METHOD: i64 = -32_601;
}

/// A message that the host sends. Without an id nobody answers it.
#[derive(Debug, Serialize)]
pub struct Request<'a, P> {
    jsonrpc: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<u64>,
    method: &'a str,
    params: P,
}

impl<'a, P: Serialize> Request<'a, P> {
    /// A question, whose answer names the same id.
    pub const fn new(id: u64, method: &'a str, params: P) -> Self {
        Self {
            jsonrpc: JSON_RPC,
            id: Some(id),
            method,
            params,
        }
    }

    /// Something that is only told.
    pub const fn notice(method: &'a str, params: P) -> Self {
        Self {
            jsonrpc: JSON_RPC,
            id: None,
            method,
            params,
        }
    }
}

/// Why a program did not do what it was asked, in its own words.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Fault {
    /// The number of the error.
    pub code: i64,
    /// What it says.
    #[serde(default)]
    pub message: String,
}

/// The text is no message.
#[derive(Debug, Error)]
#[error("the program wrote something that is no message of JSON-RPC")]
pub struct NotUnderstood;

/// A message that a program sent.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// The answer to a question.
    Answer {
        /// The id of the question.
        id: u64,
        /// What it says.
        result: Result<Value, Fault>,
    },
    /// A question of the program's own, which waits for an answer.
    Question {
        /// Its id, in whatever form the program chose.
        id: Value,
        /// What it asks for.
        method: String,
        /// With what.
        params: Value,
    },
    /// Something that is only told.
    Notice,
}

#[derive(Deserialize)]
struct Frame {
    #[serde(default)]
    id: Option<Value>,
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    params: Value,
    #[serde(default)]
    result: Option<Value>,
    #[serde(default)]
    error: Option<Fault>,
}

impl Incoming {
    /// Reads one message.
    ///
    /// # Errors
    /// [`NotUnderstood`] when the text is none.
    pub fn read(text: &[u8]) -> Result<Self, NotUnderstood> {
        let frame: Frame = serde_json::from_slice(text).map_err(|_| NotUnderstood)?;
        match (frame.id, frame.method) {
            (Some(id), Some(method)) => Ok(Self::Question {
                id,
                method,
                params: frame.params,
            }),
            (None, Some(_)) => Ok(Self::Notice),
            (Some(id), None) => Ok(Self::Answer {
                id: id.as_u64().ok_or(NotUnderstood)?,
                // A result of `null` is read as none, and says the same.
                result: frame
                    .error
                    .map_or_else(|| Ok(frame.result.unwrap_or_default()), Err),
            }),
            (None, None) => Err(NotUnderstood),
        }
    }
}

/// Who asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Host {
    /// Its name.
    pub name: String,
    /// Its version.
    pub version: String,
}

/// The parameters of `initialize`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Initialize {
    /// The version of the contract that the host speaks.
    pub protocol: u32,
    /// Who asks.
    pub host: Host,
    /// The root of the checkout, as an absolute path.
    pub root: String,
    /// The commit that will be asked about, or that the local files lie on.
    pub revision: Revision,
    /// Which files over that commit.
    pub layer: Layer,
    /// The languages that it is allowed to speak of.
    pub languages: Vec<Language>,
    /// The operations that it is allowed to do.
    pub granted: Vec<Operation>,
    /// How long one answer may take.
    pub deadline_ms: u64,
}

/// What a program says it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stated {
    /// Its id.
    pub id: AdapterId,
    /// Its version.
    pub version: String,
}

/// The result of `initialize`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Initialized {
    /// The version of the contract that the program speaks.
    pub protocol: u32,
    /// What it says it is.
    pub adapter: Stated,
    /// The languages that it knows.
    pub languages: Vec<Language>,
    /// What it can do, by name. A name that this version does not know is passed over.
    pub operations: Vec<String>,
    /// Whether its answers can be checked against the text that they are about.
    #[serde(default)]
    pub verifiable: bool,
}

/// Why the answer to `initialize` is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum HelloRefused {
    /// It speaks another version of the contract.
    #[error("it speaks version {0} of the contract and yw speaks version {PROTOCOL}")]
    Protocol(u64),
    /// It is not the result of `initialize`.
    #[error("its answer to initialize cannot be read")]
    Unreadable,
}

impl Initialized {
    /// Reads the result of `initialize`. The version of the contract is looked at first, since the rest
    /// may have another form in another version.
    ///
    /// # Errors
    /// [`HelloRefused`] when the program cannot be talked to.
    pub fn read(result: Value) -> Result<Self, HelloRefused> {
        let protocol = result.get("protocol").and_then(Value::as_u64);
        match protocol {
            Some(protocol) if protocol == u64::from(PROTOCOL) => {
                serde_json::from_value(result).map_err(|_| HelloRefused::Unreadable)
            }
            Some(protocol) => Err(HelloRefused::Protocol(protocol)),
            None => Err(HelloRefused::Unreadable),
        }
    }

    /// The operations that it can do and this version knows, each once.
    pub fn offers(&self) -> Vec<Operation> {
        let stated = |operation: &Operation| {
            let name = operation.name();
            self.operations.iter().any(|stated| stated == name)
        };
        Operation::ALL.into_iter().filter(stated).collect()
    }
}

/// A file that something is asked of, in the state that the host knows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileAsked {
    /// The path from the root.
    pub path: RelativePath,
    /// The digest of the bytes that are meant.
    pub digest: Digest,
}

/// The files of `facts/fetch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchedFacts<F> {
    /// The files.
    pub files: Vec<F>,
}

/// One file of the result of `facts/fetch`. It holds the facts or says why there are none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchedFile {
    /// The path as the program writes it.
    pub path: String,
    /// The digest of the bytes that it read.
    pub digest: Digest,
    /// The facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<Box<FileFacts>>,
    /// Why there are none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The parameters of `facts/version`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactsVersionAsked {
    /// The commit that will be asked about.
    pub revision: Revision,
}

/// The result of `facts/version`: what the index of a program is of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactsVersionStated {
    /// The commit that the index was made for.
    pub revision: Revision,
}

/// A place in the files that the host knows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedPlace {
    /// The path from the root.
    pub path: RelativePath,
    /// The digest of the bytes that are meant.
    pub digest: Digest,
    /// The bytes of the name.
    pub span: Span,
    /// The line and the column of its first byte.
    pub place: Place,
    /// The qualified name of the definition, when a definition is asked about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualified: Option<String>,
}

/// The parameters of the operations that ask about a place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    /// The place.
    pub address: AskedPlace,
}

/// Where in a file something stands, as a program says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StatedPlace {
    /// By its bytes.
    Bytes {
        /// The bytes.
        span: Span,
    },
    /// By a line and a column, both counted from one.
    LineAndColumn {
        /// The place.
        place: Place,
        /// What the column counts.
        encoding: Encoding,
    },
}

/// A place as a program says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatedLocation {
    /// The path as the program writes it.
    pub path: String,
    /// The digest of the bytes that it read; none from a program that cannot say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<Digest>,
    /// Where in the file.
    #[serde(flatten)]
    pub at: StatedPlace,
}

/// The result of an operation that asks about a place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Located {
    /// The commit that it answered for; none from a program that cannot say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<Revision>,
    /// The places.
    pub locations: Vec<StatedLocation>,
}

/// The parameters of `overview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverviewAsked {
    /// The question as it was asked.
    pub question: String,
}

/// The result of `overview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverviewStated {
    /// The text.
    pub text: String,
}
