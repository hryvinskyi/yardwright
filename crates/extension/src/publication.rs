//! The two calls by which a program publishes: one asks for it, the other only asks what became of it.
//!
//! The asking side can break off at any moment and does not remember what it had asked for. So a program
//! keeps to these rules:
//!
//! - The same key comes again after a break. What is done for a key is not done a second time, and what is
//!   begun for it is brought to its end. Only a key that stands where the program publishes makes sure of
//!   that.
//! - What it does not know for certain, it does not say: [`PublishAnswer::Refused`] and
//!   [`PublishedAnswer::Absent`] are for what is certain, and the outcome `broken` for everything else.
//! - It ends by itself within the seconds that are left. When the asking side is gone, nobody else stops it.

use serde::{Deserialize, Serialize};

use crate::protocol::{AnswerError, Asking, Operation, Protocol, answer, owed};
use crate::settings::Settings;

/// What a program is asked to publish.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct PublishRequest<'a> {
    /// The version of the calls that the rest is written by.
    pub protocol: Protocol,
    /// What tells this publication from every other. It is the same each time that this one is asked for.
    pub key: &'a str,
    /// Where it goes, by the name that the project gives it.
    pub recipient: &'a str,
    /// What tells the changes together, as they are published, from others.
    pub candidate: &'a str,
    /// The full id of the commit that holds all changes.
    pub commit: &'a str,
    /// The full id of the commit that the changes are joined onto.
    pub base: &'a str,
    /// The changes, in the order in which they were joined.
    pub changes: &'a [ChangeSent<'a>],
    /// The git folder that has the commit, as a full path.
    pub repository: &'a str,
    /// What the program is set to.
    pub settings: &'a Settings,
    /// How many seconds are left. The program is stopped after them.
    pub seconds_left: u64,
}

/// One of the changes that are published together.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct ChangeSent<'a> {
    /// Its name.
    pub name: &'a str,
    /// The commit at which it was taken.
    pub revision: &'a str,
    /// What it is about.
    pub title: &'a str,
}

/// What a program is asked to tell of a publication. It only looks: it begins nothing and finishes nothing.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct PublishedRequest<'a> {
    /// The version of the calls that the rest is written by.
    pub protocol: Protocol,
    /// The key by which it was asked to publish, if it was.
    pub key: &'a str,
    /// Where it goes, by the name that the project gives it.
    pub recipient: &'a str,
    /// What tells the changes together, as they are published, from others.
    pub candidate: &'a str,
    /// The full id of the commit that holds all changes.
    pub commit: &'a str,
    /// The git folder that has the commit, as a full path.
    pub repository: &'a str,
    /// What the program is set to.
    pub settings: &'a Settings,
    /// How many seconds are left. The program is stopped after them.
    pub seconds_left: u64,
}

/// What a program answers when it is asked to publish. The texts are as the program wrote them and none is
/// blank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishAnswer {
    /// The request is accepted. That is not yet a version that works.
    Taken {
        /// What it goes by where it was accepted.
        reference: String,
    },
    /// Nothing is done for the key, neither now nor by an earlier call, and that is certain.
    Refused {
        /// Why not.
        reason: String,
    },
    /// The program failed, or does not know what came of it. Something may have been done.
    Broken {
        /// What went wrong.
        reason: String,
    },
}

/// What a program tells of a publication. The texts are as the program wrote them and none is blank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishedAnswer {
    /// Nothing is done for the key, and that is certain.
    Absent,
    /// Something is done and not all of it. Nothing works on it any more, and to be asked to publish by the
    /// same key once more brings it to its end. After [`Taken`](Self::Taken) nobody asks once more: what was
    /// accepted and stopped halfway has [`Failed`](Self::Failed).
    Begun {
        /// What is left to do.
        reason: String,
    },
    /// The request is accepted, and the version does not work yet.
    Taken {
        /// What it goes by where it was accepted.
        reference: String,
    },
    /// The version works there.
    Live {
        /// What it is called there.
        version: String,
        /// The full id of the commit it is made of: 40 or 64 characters `0-9a-f`. `None` when the program
        /// does not know it.
        commit: Option<String>,
    },
    /// It came to its end, and the version does not work there.
    Failed {
        /// Why not.
        reason: String,
    },
    /// The program failed, or does not know what became of the publication.
    Broken {
        /// What went wrong.
        reason: String,
    },
}

const NO_REFERENCE: &str = "it accepts the request and gives no reference to it";
const NO_REASON: &str = "its outcome needs a reason, and it gives none";

impl Asking for PublishRequest<'_> {
    const OPERATION: Operation = Operation::Publish;
    type Answer = PublishAnswer;

    fn read(id: &str, printed: &[u8]) -> Result<PublishAnswer, AnswerError> {
        let said: PublishSaid = answer(id, Self::OPERATION, printed)?;
        let reason = owed(said.reason, NO_REASON);
        Ok(match said.outcome {
            PublishOutcome::Taken => PublishAnswer::Taken {
                reference: owed(said.reference, NO_REFERENCE)?,
            },
            PublishOutcome::Refused => PublishAnswer::Refused { reason: reason? },
            PublishOutcome::Broken => PublishAnswer::Broken { reason: reason? },
        })
    }
}

impl Asking for PublishedRequest<'_> {
    const OPERATION: Operation = Operation::Published;
    type Answer = PublishedAnswer;

    fn read(id: &str, printed: &[u8]) -> Result<PublishedAnswer, AnswerError> {
        let said: PublishedSaid = answer(id, Self::OPERATION, printed)?;
        let reason = owed(said.reason, NO_REASON);
        Ok(match said.outcome {
            PublishedOutcome::Absent => PublishedAnswer::Absent,
            PublishedOutcome::Begun => PublishedAnswer::Begun { reason: reason? },
            PublishedOutcome::Taken => PublishedAnswer::Taken {
                reference: owed(said.reference, NO_REFERENCE)?,
            },
            PublishedOutcome::Live => PublishedAnswer::Live {
                version: owed(
                    said.version,
                    "it says that a version works and does not name it",
                )?,
                commit: said.commit.map(in_full).transpose()?,
            },
            PublishedOutcome::Failed => PublishedAnswer::Failed { reason: reason? },
            PublishedOutcome::Broken => PublishedAnswer::Broken { reason: reason? },
        })
    }
}

/// The `commit`, when it is a full id. A shortened one equals no full one that it is compared with.
fn in_full(commit: String) -> Result<String, AnswerError> {
    let digits = |text: &str| text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if matches!(commit.len(), 40 | 64) && digits(&commit) {
        Ok(commit)
    } else {
        Err(AnswerError::Rule(
            "it names a commit by something else than its full id of 40 or 64 characters 0-9a-f",
        ))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum PublishOutcome {
    Taken,
    Refused,
    Broken,
}

/// The result of a request to publish as it is written.
#[derive(Deserialize)]
struct PublishSaid {
    outcome: PublishOutcome,
    reference: Option<String>,
    reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum PublishedOutcome {
    Absent,
    Begun,
    Taken,
    Live,
    Failed,
    Broken,
}

/// The result of a question about a publication as it is written.
#[derive(Deserialize)]
struct PublishedSaid {
    outcome: PublishedOutcome,
    reference: Option<String>,
    version: Option<String>,
    commit: Option<String>,
    reason: Option<String>,
}

#[cfg(test)]
#[path = "publication_tests.rs"]
mod tests;
