//! A failure as the one sentence that leaves the machine. The browser shows it, so it names no place
//! on the machine's disk, and says what the failure has to tell elsewhere where its own sentence
//! repeats a program or the settings.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::commands::said::{Elsewhere, without_paths};
pub(in crate::commands::run) use crate::commands::said::{
    as_programs_name, places, without_folders,
};
use crate::failure::Failure;

/// Where whoever reads in the browser that something is kept from them finds it.
pub(in crate::commands::run) const SAID_THERE: &str =
    "The terminal of yw run listen on that machine says why.";

/// Why an order was not carried out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::commands::run) struct Refusal {
    /// The sentence the server is told.
    pub(in crate::commands::run) why: String,
    /// The whole reason, for the terminal on this machine, where the sentence keeps some of it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    here: Option<String>,
}

impl Refusal {
    /// The refusal a failure is: a sentence without the directories in `hidden`, or what the failure
    /// has to tell elsewhere. Where that is not all of it, where the rest is said follows.
    pub(in crate::commands::run) fn of(failure: &Failure, hidden: &[PathBuf]) -> Self {
        match Elsewhere::of(failure) {
            Elsewhere::Message(message) => for_the_server(message, hidden).into(),
            Elsewhere::All(told) => told.into(),
            Elsewhere::Less(told) => Self {
                why: format!("{told} {SAID_THERE}"),
                here: Some(failure.message.clone()),
            },
        }
    }

    /// Why, for whoever is at this machine.
    pub(in crate::commands::run) fn in_full(&self) -> &str {
        self.here.as_deref().unwrap_or(&self.why)
    }
}

impl<T: Into<String>> From<T> for Refusal {
    fn from(why: T) -> Self {
        Self {
            why: why.into(),
            here: None,
        }
    }
}

/// A failure's message in one sentence without the directories in `hidden` or any other absolute
/// path, each told by the name of its last part.
fn for_the_server(message: &str, hidden: &[PathBuf]) -> String {
    let mut lines = message.trim().lines();
    let first = lines.next().unwrap_or_default().trim_end();
    let ended = |text: &str| text.ends_with(['.', '!', '?']);
    let whole = if ended(first) {
        first
    } else {
        // The line leads over to the ones below it.
        match first.rsplit_once(". ") {
            Some((sentences, _)) if lines.next().is_some() => sentences,
            _ => first,
        }
    };
    let mut said = without_paths(whole, hidden);
    if whole.starts_with('/') {
        said.insert_str(0, "The file ");
    }
    if !ended(&said) {
        said.push('.');
    }
    said
}

#[cfg(test)]
#[path = "said_tests.rs"]
mod tests;
