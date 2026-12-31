//! The call by which a program judges work.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::protocol::{AnswerError, Answering, Asking, Operation, Protocol, answer};
use crate::settings::Settings;
use crate::verdict::{CheckAnswer, Said};

/// What a program is asked to judge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CheckRequest<'a> {
    /// The version of the calls that the rest is written by.
    pub protocol: Protocol,
    /// What the check is called where it is set up. One program can be several checks.
    pub check: Cow<'a, str>,
    /// The folder with the work, as a full path.
    pub tree: Cow<'a, str>,
    /// The commit that the folder stands at.
    pub commit: Cow<'a, str>,
    /// The file with the names of the work's files, as a full path: the regular files of the
    /// commit, by their paths from the top of the folder, each ended by a byte of zero. A link and
    /// a repository within the repository are not among them.
    pub files: Cow<'a, str>,
    /// What this check is set to.
    pub settings: Cow<'a, Settings>,
    /// How many seconds are left. The program is stopped after them.
    pub seconds_left: u64,
    /// What the asking side tells of the work beside that, by names that it chooses.
    pub context: Cow<'a, BTreeMap<String, String>>,
}

impl Asking for CheckRequest<'_> {
    const OPERATION: Operation = Operation::Check;
    type Answer = CheckAnswer;

    fn reads(&self) -> Vec<&Path> {
        let files = Path::new(self.files.as_ref());
        [Some(Path::new(self.tree.as_ref())), files.parent()]
            .into_iter()
            .flatten()
            .collect()
    }

    fn read(id: &str, printed: &[u8]) -> Result<CheckAnswer, AnswerError> {
        answer::<Said>(id, Self::OPERATION, printed)?.judged()
    }
}

impl Answering for CheckRequest<'_> {
    type Written = Said;

    fn written(answer: CheckAnswer) -> Said {
        answer.verdict.into()
    }
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
