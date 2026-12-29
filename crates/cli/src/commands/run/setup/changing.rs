//! What every change of the run settings from the browser has in common, whichever form asks for it:
//! the turn to make it, the files it writes together, and what is told of one that was not made.

use std::fmt::Display;
use std::path::Path;

use yw_client::private_file;

use super::made::Made;
use super::turn::SettingsTurn;
use super::{Setups, Unread, is_link};
use crate::failure::sentence;

/// What whoever asked is told, and what is said on this machine's terminal of it.
pub(in super::super) struct Told<A> {
    pub(in super::super) answer: A,
    pub(in super::super) news: Option<String>,
}

impl<A> From<A> for Told<A> {
    fn from(answer: A) -> Self {
        Self { answer, news: None }
    }
}

impl<A> Told<A> {
    /// The same news with what `other` makes of the answer.
    pub(in super::super) fn map<B>(self, other: impl FnOnce(A) -> B) -> Told<B> {
        Told {
            answer: other(self.answer),
            news: self.news,
        }
    }
}

/// Why nothing was changed.
pub(super) enum Unchanged<A> {
    /// Whoever asked is told all of it.
    Told(A),
    /// It could not be written, and why is for the person at this machine alone.
    NotWritten(String),
}

impl<A> Unchanged<A> {
    /// What is told of it: that `subject` is as it was, and to whoever asked no more than `not_written`
    /// where the reason is for the terminal.
    pub(super) fn told(self, subject: &str, not_written: A) -> Told<A> {
        match self {
            Self::Told(answer) => answer.into(),
            Self::NotWritten(why) => Told {
                answer: not_written,
                news: Some(format!(
                    "{subject} was to be changed from the browser, and was not: {}",
                    sentence(&why)
                )),
            },
        }
    }
}

pub(super) fn not_written<A>(why: impl Display) -> Unchanged<A> {
    Unchanged::NotWritten(why.to_string())
}

/// Why the files of a change were not written.
pub(super) enum Unwritten {
    /// One of them is a link, which yw does not write through.
    Linked,
    /// The disk did not take them.
    Failed(String),
}

impl Setups {
    /// The turn to change the run settings. Its lock lies beside the file, and none is left where there
    /// is no such file.
    pub(super) fn turn<A>(&self) -> Result<SettingsTurn, Unchanged<A>>
    where
        Unchanged<A>: From<Unread>,
    {
        if !self.settings.exists() {
            return Err(Unread::NoFile.into());
        }
        SettingsTurn::to_change(&self.settings).map_err(not_written)
    }

    /// Writes `files`, and with them that the change was `made`: one that is told as made has to be.
    pub(super) fn put<'a>(
        &self,
        mut files: Vec<(&'a Path, String)>,
        made: &'a Made,
    ) -> Result<(), Unwritten> {
        files.push((made.path(), made.text()));
        if files.iter().any(|(path, _)| is_link(path)) {
            return Err(Unwritten::Linked);
        }
        private_file::write_all(&files, &self.principal)
            .map_err(|error| Unwritten::Failed(error.to_string()))
    }
}

#[cfg(test)]
#[path = "changing_tests.rs"]
mod tests;
