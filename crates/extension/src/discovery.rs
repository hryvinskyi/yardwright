//! The call by which a program says what a project consists of and which commands judge it.

use std::borrow::Cow;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::found::{ByKeys, DiscoverAnswer};
use crate::protocol::{AnswerError, Answering, Asking, Operation, Protocol, answer};

/// What a program is asked to look at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DiscoverRequest<'a> {
    /// The version of the calls that the rest is written by.
    pub protocol: Protocol,
    /// The folder with the project, as a full path.
    pub tree: Cow<'a, str>,
    /// The file with the names of the project's files, as a full path: each by its path from the top of the
    /// folder, ended by a byte of zero. New files are among them, and so is a link that git tracks: look where
    /// it leads before you follow it. A file can be gone, or have become a link, by the time that it is opened.
    /// Left out without a word are what git ignores, repositories within the repository, names that are not
    /// UTF-8, and those after the first 200,000. In a folder that is no repository these are left out: links,
    /// hidden folders, and folders that are called `node_modules`, `target` or `vendor`.
    pub files: Cow<'a, str>,
    /// How many seconds are left. The program is stopped after them.
    pub seconds_left: u64,
}

impl Asking for DiscoverRequest<'_> {
    const OPERATION: Operation = Operation::Discover;
    type Answer = DiscoverAnswer;

    fn reads(&self) -> Vec<&Path> {
        let files = Path::new(self.files.as_ref());
        [Some(Path::new(self.tree.as_ref())), files.parent()]
            .into_iter()
            .flatten()
            .collect()
    }

    fn read(id: &str, printed: &[u8]) -> Result<DiscoverAnswer, AnswerError> {
        let ByKeys(found) = answer::<ByKeys<DiscoverAnswer>>(id, Self::OPERATION, printed)?;
        found.hold()?;
        Ok(found)
    }
}

impl Answering for DiscoverRequest<'_> {
    type Written = DiscoverAnswer;

    fn written(answer: DiscoverAnswer) -> DiscoverAnswer {
        answer
    }
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
