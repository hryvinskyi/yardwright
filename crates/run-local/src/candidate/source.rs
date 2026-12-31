//! The changes that are to go out, as a command of the project lists them.

use std::path::Path;
use std::process::{Command, ExitStatus};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use serde::Deserialize;
use thiserror::Error;

use yw_candidate::{ChangeName, NotAName, NotARevision, Revision};
use yw_domain::item::{ExternalRefError, ItemKey};
use yw_domain::run::story::plain_line;
use yw_supervise::{CaptureError, capture_into};

use super::scenario::ChangesCommand;
use crate::environment::Environment;

/// How long the command may take.
const PATIENCE: Duration = Duration::from_secs(5 * 60);

/// How much it may print.
const MOST: usize = 1024 * 1024;

/// How much of its complaint is told: the end, which says what was wrong.
const COMPLAINT_CHARS: usize = 600;

/// A change that is to go out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedChange {
    /// What the project calls it.
    pub name: ChangeName,
    /// The commit that brings it.
    pub revision: Revision,
    /// The changes that the project says it needs.
    pub needs: Vec<ChangeName>,
    /// The item it was made for.
    pub item: Option<ItemKey>,
    /// What it is about.
    pub title: Option<String>,
}

/// Why it is not known which changes are to go out.
#[derive(Debug, Error)]
pub enum SourceError {
    /// The command could not be run to its end.
    #[error("the command that lists the changes did not answer: {0}")]
    NoAnswer(CaptureError),
    /// It failed.
    #[error("the command that lists the changes failed ({status}): {complaint}")]
    Failed {
        /// How it ended.
        status: ExitStatus,
        /// What it said last.
        complaint: String,
    },
    /// It printed something else.
    #[error("the command that lists the changes printed no list of them: {0}")]
    Unreadable(#[from] serde_json::Error),
    /// A change has a name that none may have.
    #[error("the list of changes: '{}' is no name: {why}", plain_line(name))]
    Name {
        /// What stands there.
        name: String,
        /// The rule for one.
        why: NotAName,
    },
    /// A change names no commit.
    #[error(
        "the list of changes: {change} is at '{}': {why}",
        plain_line(revision)
    )]
    Revision {
        /// The change.
        change: ChangeName,
        /// What stands there.
        revision: String,
        /// The rule for one.
        why: NotARevision,
    },
    /// A change names no item where it should.
    #[error(
        "the list of changes: {change} is for the item '{}': {why}",
        plain_line(item)
    )]
    Item {
        /// The change.
        change: ChangeName,
        /// What stands there.
        item: String,
        /// The rule for one.
        why: ExternalRefError,
    },
}

/// What the command prints.
#[derive(Deserialize)]
struct Answer {
    /// The changes, in the order in which they are joined where nothing else decides.
    changes: Vec<Row>,
}

/// One change of the list.
#[derive(Deserialize)]
struct Row {
    /// What the project calls it: the number of a pull request, a branch.
    id: String,
    /// The full name of the commit that brings it.
    revision: String,
    /// The ids of the changes that have to go out before it.
    #[serde(default)]
    needs: Vec<String>,
    /// The item it was made for, like `gh:acme/widgets#42`.
    item: Option<String>,
    /// What it is about, for the list of what goes out.
    title: Option<String>,
}

impl ChangesCommand {
    /// Asks the command, at the top of `checkout`, which changes are to go out. It gets `environment` and
    /// may sign in to a remote.
    ///
    /// # Errors
    /// [`SourceError`] when it fails or prints anything but a list of changes.
    pub fn list(
        &self,
        checkout: &Path,
        environment: &Environment<'_>,
        stop: &AtomicBool,
    ) -> Result<Vec<ListedChange>, SourceError> {
        let mut command = Command::new("sh");
        command
            .args(["-c", &self.command])
            .current_dir(checkout)
            .env_clear()
            .envs(environment.of_source());
        let mut printed = Vec::new();
        let take = |bytes: &[u8]| {
            if printed.len().saturating_add(bytes.len()) > MOST {
                return Err(CaptureError::TooLarge);
            }
            printed.extend_from_slice(bytes);
            Ok(())
        };
        let deadline = Instant::now() + PATIENCE;
        let (status, said) = capture_into(command, None, deadline, stop, take)
            .map_err(|failure| SourceError::NoAnswer(failure.error))?;
        if !status.success() {
            let complaint = end_of(&plain_line(&String::from_utf8_lossy(&said)));
            return Err(SourceError::Failed { status, complaint });
        }
        listed(&printed)
    }
}

/// The changes that the command `printed`.
fn listed(printed: &[u8]) -> Result<Vec<ListedChange>, SourceError> {
    let answer: Answer = serde_json::from_slice(printed)?;
    answer.changes.into_iter().map(Row::parse).collect()
}

impl Row {
    fn parse(self) -> Result<ListedChange, SourceError> {
        let name = name(self.id)?;
        let revision = match Revision::parse(self.revision.as_str()) {
            Ok(revision) => revision,
            Err(why) => {
                return Err(SourceError::Revision {
                    change: name,
                    revision: self.revision,
                    why,
                });
            }
        };
        let item = match self.item.as_deref().map(ItemKey::parse).transpose() {
            Ok(item) => item,
            Err(why) => {
                return Err(SourceError::Item {
                    change: name,
                    item: self.item.unwrap_or_default(),
                    why,
                });
            }
        };
        let title = self.title.map(|title| plain_line(&title));
        Ok(ListedChange {
            name,
            revision,
            needs: self
                .needs
                .into_iter()
                .map(self::name)
                .collect::<Result<_, _>>()?,
            item,
            title: title.filter(|title| !title.is_empty()),
        })
    }
}

fn name(text: String) -> Result<ChangeName, SourceError> {
    ChangeName::parse(text.as_str()).map_err(|why| SourceError::Name { name: text, why })
}

/// The last characters of `text`, as many as are told.
fn end_of(text: &str) -> String {
    let skipped = text.chars().count().saturating_sub(COMPLAINT_CHARS);
    text.chars().skip(skipped).collect()
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
