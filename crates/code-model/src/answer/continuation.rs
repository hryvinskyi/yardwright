//! How an answer that a limit ended is gone on with.

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::digest::{Digest, EncodeError};

/// How many digits of its digest a continuation carries.
const CHECK_DIGITS: usize = 16;

/// The text that asks for the next part of an answer. Whoever holds it only sends it back: what it
/// says is for the program that made it.
///
/// It is no secret and gives no right. It carries a check, so that one which was cut or changed on
/// its way is told from one that is good.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Continuation(String);

/// Where a walk through a graph stood when a limit ended it. The walk over the same graph with the
/// same question is always the same sequence, so counting tells the place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    /// How many definitions were gone through whole.
    pub nodes: u32,
    /// How many links of the next definition were told.
    pub links: u32,
}

/// What a continuation says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resumption {
    /// The snapshots that the answer is of, in the order in which the question names them.
    pub snapshots: Vec<Digest>,
    /// The digest of the question.
    pub question: Digest,
    /// The digest of what the reader may see.
    pub scope: Digest,
    /// Where the walk stood.
    pub cursor: Cursor,
}

/// Why an answer cannot be gone on with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ContinuationRefused {
    /// The text is not a continuation, or not a whole one.
    #[error("the continuation is damaged; ask the question again")]
    Damaged,
    /// It is of another question.
    #[error("the continuation is of another question")]
    OtherQuestion,
    /// The reader may see more or less than when the answer began.
    #[error("what you may see has changed since the answer began; ask the question again")]
    ScopeChanged,
    /// The graph is another one than when the answer began.
    #[error("the code has changed since the answer began; ask the question again")]
    SnapshotChanged,
}

impl Continuation {
    /// Writes down where a walk stood.
    ///
    /// # Errors
    /// [`EncodeError`] when it cannot be written as JSON.
    pub fn seal(resumption: &Resumption) -> Result<Self, EncodeError> {
        let said = serde_json::to_vec(resumption)?;
        Ok(Self(format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(&said),
            check(&said)
        )))
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Reads what it says, whatever question it is of.
    ///
    /// # Errors
    /// [`ContinuationRefused::Damaged`] when it is not a whole continuation.
    pub fn open(&self) -> Result<Resumption, ContinuationRefused> {
        let damaged = ContinuationRefused::Damaged;
        let (said, checked) = self.0.split_once('.').ok_or(damaged)?;
        let said = URL_SAFE_NO_PAD.decode(said).map_err(|_| damaged)?;
        if check(&said) != checked {
            return Err(damaged);
        }
        serde_json::from_slice(&said).map_err(|_| damaged)
    }

    /// Where to go on, when it is of this question over these snapshots with the same rights.
    ///
    /// # Errors
    /// [`ContinuationRefused`] says what differs.
    pub fn resume(
        &self,
        snapshots: &[Digest],
        question: Digest,
        scope: Digest,
    ) -> Result<Cursor, ContinuationRefused> {
        let said = self.open()?;
        if said.question != question {
            return Err(ContinuationRefused::OtherQuestion);
        }
        if said.scope != scope {
            return Err(ContinuationRefused::ScopeChanged);
        }
        if said.snapshots != snapshots {
            return Err(ContinuationRefused::SnapshotChanged);
        }
        Ok(said.cursor)
    }
}

fn check(said: &[u8]) -> String {
    Digest::of(said)
        .to_string()
        .chars()
        .take(CHECK_DIGITS)
        .collect()
}

impl From<String> for Continuation {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl fmt::Display for Continuation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
