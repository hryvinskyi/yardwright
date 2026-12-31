//! The comparisons that were made on this machine.

use std::path::PathBuf;

use serde::Serialize;
use time::OffsetDateTime;

use super::journal::{Journal, Journals, Key};
use super::wording::counted;
use crate::commands::kept::size_of;
use crate::output::moment;

const KIB: u64 = 1024;

/// All of them.
#[derive(Serialize)]
pub(super) struct Kept {
    comparisons: Vec<One>,
}

#[derive(Serialize)]
struct One {
    key: Key,
    #[serde(flatten)]
    known: Known,
    /// Whether a process works with it now.
    under_way: bool,
    /// How much room it takes.
    bytes: u64,
}

/// What can be said of a comparison.
#[derive(Serialize)]
#[serde(untagged)]
enum Known {
    Read {
        title: String,
        checkout: PathBuf,
        #[serde(with = "time::serde::rfc3339")]
        began_at: OffsetDateTime,
        /// How many attempts were begun.
        attempts: usize,
    },
    Unread {
        unread: String,
    },
}

impl Kept {
    /// Those that `journals` keep, the last one that was begun at the end.
    pub(super) fn of(journals: &Journals) -> Self {
        let mut comparisons: Vec<One> = journals.all().iter().map(One::of).collect();
        comparisons.sort_by_key(|one| match &one.known {
            Known::Read { began_at, .. } => Some(*began_at),
            Known::Unread { .. } => None,
        });
        Self { comparisons }
    }

    /// They as lines for a person.
    pub(super) fn text(&self) -> String {
        if self.comparisons.is_empty() {
            return "No comparison was made on this machine.".to_owned();
        }
        let lines: Vec<String> = self.comparisons.iter().map(One::line).collect();
        lines.join("\n")
    }
}

impl One {
    fn of(journal: &Journal) -> Self {
        let read = journal.read().map_err(|unread| unread.to_string());
        let attempts = journal.attempts().map_err(|failure| failure.message);
        let known = match read.and_then(|begun| Ok((begun, attempts?.len()))) {
            Ok((begun, attempts)) => Known::Read {
                title: begun.title.to_string(),
                checkout: begun.checkout,
                began_at: begun.began_at,
                attempts,
            },
            Err(unread) => Known::Unread { unread },
        };
        Self {
            key: journal.key().clone(),
            known,
            under_way: journal.is_under_way(),
            bytes: size_of(journal.dir()),
        }
    }

    fn line(&self) -> String {
        let key = &self.key;
        let known = match &self.known {
            Known::Read {
                title,
                checkout,
                began_at,
                attempts,
            } => format!(
                " {title}: {}, begun {} in {}",
                counted(*attempts, "attempt", "attempts"),
                moment(*began_at),
                checkout.display()
            ),
            Known::Unread { unread } => format!(": {unread}"),
        };
        let under_way = if self.under_way { ", under way" } else { "" };
        let size = self.bytes.div_ceil(KIB);
        format!("{key}{known}{under_way}, {size} KiB")
    }
}
