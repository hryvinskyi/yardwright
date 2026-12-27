//! What a run knows of its pictures: for each view and side the picture, or why there is none.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use yw_domain::commit::CommitSha;
use yw_domain::run::view::{After, Picture, PngSize, ViewName};

use super::Side;

/// Why there is no picture. The words are for whoever reads of the change, so they name neither a place
/// on the machine nor anything a command printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoPicture {
    /// The command failed.
    #[error("The command that takes the picture ended with exit code {0}.")]
    Exited(i32),
    /// A signal ended the command.
    #[error("The command that takes the picture was ended by a signal.")]
    EndedBySignal,
    /// The command left nothing.
    #[error("The command that takes the picture left no file.")]
    NoFile,
    /// The command left something else than a PNG file.
    #[error(
        "What the command left is no PNG picture with sides of 1 to {} pixels.",
        PngSize::MAX_SIDE
    )]
    NotPng,
    /// The command left too much.
    #[error("The picture is larger than {} MiB.", Picture::MAX_BYTES / (1024 * 1024))]
    TooLarge,
    /// The command took longer than it may.
    #[error("The time of the command that takes the picture was up.")]
    OutOfTime,
    /// The command was not started, so that the work keeps the time it needs.
    #[error("The run had too little time left to take the picture.")]
    NoTimeLeft,
}

/// What is said of a commit that nobody took a picture of.
const NOT_OF_THIS_COMMIT: &str = "No picture was taken of this commit.";

/// The pictures of a run, by the names of the views.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Pictures(BTreeMap<ViewName, Sides>);

/// What is known of one view.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Sides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before: Option<Attempt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<Attempt>,
}

/// What came of the last command that was to take a picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Attempt {
    /// The picture, which names the commit it shows.
    Picture(Picture),
    /// None, of this commit.
    Missing { why: NoPicture, commit: CommitSha },
}

impl Pictures {
    /// Whether no picture was ever to be taken: there is neither one nor a reason why there is none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// How `view` looked before the work.
    pub fn before(&self, view: &ViewName) -> Option<&Picture> {
        match self.attempt(view, Side::Before)? {
            Attempt::Picture(picture) => Some(picture),
            Attempt::Missing { .. } => None,
        }
    }

    /// How `view` looks at `commit`, which the work came to, or why no picture shows that. A picture of
    /// another commit is none of this one.
    pub fn after(&self, view: &ViewName, commit: &CommitSha) -> After {
        match self.attempt(view, Side::After) {
            Some(Attempt::Picture(picture)) if picture.commit() == commit => {
                After::Picture(picture.clone())
            }
            Some(Attempt::Missing { why, commit: of }) if of == commit => {
                After::Missing(why.to_string())
            }
            Some(_) | None => After::Missing(NOT_OF_THIS_COMMIT.to_owned()),
        }
    }

    /// Whether there is a picture of `view` on `side` that shows `commit`.
    pub(crate) fn has(&self, view: &ViewName, side: Side, commit: &CommitSha) -> bool {
        matches!(self.attempt(view, side), Some(Attempt::Picture(picture)) if picture.commit() == commit)
    }

    /// Takes over `picture` of `view`, in the place of what was known of that side.
    pub(crate) fn keep(&mut self, view: &ViewName, side: Side, picture: Picture) {
        self.set(view, side, Attempt::Picture(picture));
    }

    /// Takes over `why` there is no picture of `view` that shows `commit`, in the place of what was
    /// known of that side.
    pub(crate) fn miss(&mut self, view: &ViewName, side: Side, why: NoPicture, commit: &CommitSha) {
        let commit = commit.clone();
        self.set(view, side, Attempt::Missing { why, commit });
    }

    fn attempt(&self, view: &ViewName, side: Side) -> Option<&Attempt> {
        let sides = self.0.get(view)?;
        match side {
            Side::Before => sides.before.as_ref(),
            Side::After => sides.after.as_ref(),
        }
    }

    fn set(&mut self, view: &ViewName, side: Side, attempt: Attempt) {
        let sides = self.0.entry(view.clone()).or_default();
        let place = match side {
            Side::Before => &mut sides.before,
            Side::After => &mut sides.after,
        };
        *place = Some(attempt);
    }
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
mod tests;
