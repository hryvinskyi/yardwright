//! The three calls by which a program lends a place to run commands in: one makes the place ready, one runs
//! a command there, and one gives the place up.
//!
//! The asking side can break off at any moment. So a program keeps to these rules:
//!
//! - The same name comes again after a break and for newer work. It means the same place, which is brought to
//!   the work that the request tells of, and never a second one beside it.
//! - It gives up what stands under the name that it is given and nothing else, and to be asked for that
//!   twice is no failure.
//! - It says of a place only what is so. Whoever asks compares that with what is needed, and takes what is
//!   not said for what is not there.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::needs::{Needs, Offers};
use crate::protocol::{AnswerError, Answering, Asking, Operation, Protocol, answer, owed};
use crate::settings::Settings;

/// What a program is asked to make ready.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ProvideRequest<'a> {
    /// The version of the calls that the rest is written by.
    pub protocol: Protocol,
    /// What tells this place from every other: letters, digits and hyphens. It is the same each time that
    /// this one is asked for.
    pub name: Cow<'a, str>,
    /// The folder with the work, as a full path on the machine of whoever asks.
    pub tree: Cow<'a, str>,
    /// The commit that the folder stands at.
    pub commit: Cow<'a, str>,
    /// What the place has to have.
    pub needs: Cow<'a, Needs>,
    /// What the program is set to.
    pub settings: Cow<'a, Settings>,
    /// How many seconds are left. The program is stopped after them.
    pub seconds_left: u64,
    /// What the asking side tells of the work beside that, by names that it chooses.
    pub context: Cow<'a, BTreeMap<String, String>>,
}

/// What a program is asked to run in a place that it made ready.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExecuteRequest<'a> {
    /// The version of the calls that the rest is written by.
    pub protocol: Protocol,
    /// The name by which the place was asked for.
    pub name: Cow<'a, str>,
    /// What the program itself called the place when it was ready.
    pub handle: Cow<'a, str>,
    /// What a shell runs there, at the top of the work. What it prints goes to the standard error of the
    /// program.
    pub command: Cow<'a, str>,
    /// The variables that the command gets beside those of the place. A value can be a secret: it stands in
    /// no list of processes and in nothing that the program prints or keeps.
    pub variables: Cow<'a, BTreeMap<String, String>>,
    /// What the program is set to.
    pub settings: Cow<'a, Settings>,
    /// How many seconds are left. The program is stopped after them, and the command ends with it.
    pub seconds_left: u64,
}

/// What a program is asked to give up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReleaseRequest<'a> {
    /// The version of the calls that the rest is written by.
    pub protocol: Protocol,
    /// The name by which the place was asked for.
    pub name: Cow<'a, str>,
    /// What the program itself called the place. It is not there when the asking side never heard that the
    /// place was ready.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle: Option<Cow<'a, str>>,
    /// What the program is set to.
    pub settings: Cow<'a, Settings>,
    /// How many seconds are left. The program is stopped after them.
    pub seconds_left: u64,
}

/// What became of a place that was asked for. No text is blank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProvideAnswer {
    /// It stands ready with the work in it.
    Ready {
        /// What the program calls it.
        handle: String,
        /// What it has.
        offers: Offers,
        /// For how many seconds it stands without being asked for again. `None` when it stands until it is
        /// given up.
        stands_seconds: Option<u64>,
    },
    /// The program cannot give a place like that, now or later, and why.
    Unfit(String),
    /// The program failed, and why. Something may have been made.
    Broken(String),
}

/// What became of a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecuteAnswer {
    /// It ended by itself with this exit status: 0 to 255, where one that a signal ended has 128 and the
    /// signal.
    Ended(u8),
    /// Nobody knows how it ended, and why: the place is gone or does not answer. That says nothing of the
    /// command.
    Lost(String),
}

/// What became of a place that was to be given up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseAnswer {
    /// Nothing is left of it, or nothing was there.
    Released,
    /// Something is left or may be, and why. The same can be asked once more.
    Kept(String),
}

const NO_REASON: &str = "its outcome needs a reason, and it gives none";

impl Asking for ProvideRequest<'_> {
    const OPERATION: Operation = Operation::Provide;
    type Answer = ProvideAnswer;

    fn reads(&self) -> Vec<&Path> {
        vec![Path::new(self.tree.as_ref())]
    }

    fn read(id: &str, printed: &[u8]) -> Result<ProvideAnswer, AnswerError> {
        let said: ProvideSaid = answer(id, Self::OPERATION, printed)?;
        Ok(match said.outcome {
            ProvideOutcome::Ready => ProvideAnswer::Ready {
                handle: owed(
                    said.handle,
                    "it says that a place is ready and does not name it",
                )?,
                offers: said.offers.unwrap_or_default(),
                stands_seconds: said.stands_seconds,
            },
            ProvideOutcome::Unfit => ProvideAnswer::Unfit(owed(said.reason, NO_REASON)?),
            ProvideOutcome::Broken => ProvideAnswer::Broken(owed(said.reason, NO_REASON)?),
        })
    }
}

impl Asking for ExecuteRequest<'_> {
    const OPERATION: Operation = Operation::Execute;
    type Answer = ExecuteAnswer;

    fn read(id: &str, printed: &[u8]) -> Result<ExecuteAnswer, AnswerError> {
        let said: ExecuteSaid = answer(id, Self::OPERATION, printed)?;
        Ok(match said.outcome {
            ExecuteOutcome::Ended => ExecuteAnswer::Ended(said.status.ok_or(AnswerError::Rule(
                "it says that the command ended and gives no exit status",
            ))?),
            ExecuteOutcome::Lost => ExecuteAnswer::Lost(owed(said.reason, NO_REASON)?),
        })
    }
}

impl Asking for ReleaseRequest<'_> {
    const OPERATION: Operation = Operation::Release;
    type Answer = ReleaseAnswer;

    fn read(id: &str, printed: &[u8]) -> Result<ReleaseAnswer, AnswerError> {
        let said: ReleaseSaid = answer(id, Self::OPERATION, printed)?;
        Ok(match said.outcome {
            ReleaseOutcome::Released => ReleaseAnswer::Released,
            ReleaseOutcome::Kept => ReleaseAnswer::Kept(owed(said.reason, NO_REASON)?),
        })
    }
}

impl Answering for ProvideRequest<'_> {
    type Written = ProvideSaid;

    fn written(answer: ProvideAnswer) -> ProvideSaid {
        let said = |outcome, reason| ProvideSaid {
            outcome,
            handle: None,
            offers: None,
            stands_seconds: None,
            reason,
        };
        match answer {
            ProvideAnswer::Ready {
                handle,
                offers,
                stands_seconds,
            } => ProvideSaid {
                handle: Some(handle),
                offers: Some(offers),
                stands_seconds,
                ..said(ProvideOutcome::Ready, None)
            },
            ProvideAnswer::Unfit(reason) => said(ProvideOutcome::Unfit, Some(reason)),
            ProvideAnswer::Broken(reason) => said(ProvideOutcome::Broken, Some(reason)),
        }
    }
}

impl Answering for ExecuteRequest<'_> {
    type Written = ExecuteSaid;

    fn written(answer: ExecuteAnswer) -> ExecuteSaid {
        match answer {
            ExecuteAnswer::Ended(status) => ExecuteSaid {
                outcome: ExecuteOutcome::Ended,
                status: Some(status),
                reason: None,
            },
            ExecuteAnswer::Lost(reason) => ExecuteSaid {
                outcome: ExecuteOutcome::Lost,
                status: None,
                reason: Some(reason),
            },
        }
    }
}

impl Answering for ReleaseRequest<'_> {
    type Written = ReleaseSaid;

    fn written(answer: ReleaseAnswer) -> ReleaseSaid {
        match answer {
            ReleaseAnswer::Released => ReleaseSaid {
                outcome: ReleaseOutcome::Released,
                reason: None,
            },
            ReleaseAnswer::Kept(reason) => ReleaseSaid {
                outcome: ReleaseOutcome::Kept,
                reason: Some(reason),
            },
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
enum ProvideOutcome {
    /// The place stands ready with the work in it.
    Ready,
    /// The program cannot give a place like that.
    Unfit,
    /// The program itself failed.
    Broken,
}

/// The result of a request for a place as it is written.
#[derive(Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ProvideSaid {
    /// What became of the place, in one word.
    outcome: ProvideOutcome,
    /// What the program calls the place. `ready` needs it, and each later call for the place has it. A place
    /// that had to be made anew has another one, so that what was made in the earlier one is made again.
    #[serde(skip_serializing_if = "Option::is_none")]
    handle: Option<String>,
    /// What the place has. What is not said here counts as not there.
    #[serde(skip_serializing_if = "Option::is_none")]
    offers: Option<Offers>,
    /// For how many seconds the place stands without being asked for again. Without it, until it is given
    /// up.
    #[serde(skip_serializing_if = "Option::is_none")]
    stands_seconds: Option<u64>,
    /// Why there is no place. `unfit` and `broken` need it.
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
enum ExecuteOutcome {
    /// The command ended by itself.
    Ended,
    /// Nobody knows how it ended.
    Lost,
}

/// The result of a request to run a command as it is written.
#[derive(Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ExecuteSaid {
    /// What became of the command, in one word.
    outcome: ExecuteOutcome,
    /// Its exit status. `ended` needs it. A command that a signal ended has 128 and the signal.
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<u8>,
    /// Why nobody knows. `lost` needs it.
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
enum ReleaseOutcome {
    /// Nothing is left of the place, or nothing was there.
    Released,
    /// Something is left or may be.
    Kept,
}

/// The result of a request to give a place up as it is written.
#[derive(Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReleaseSaid {
    /// What became of the place, in one word.
    outcome: ReleaseOutcome,
    /// What is left, and why. `kept` needs it.
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

#[cfg(test)]
#[path = "environment_tests.rs"]
mod tests;
