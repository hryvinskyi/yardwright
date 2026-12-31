//! The candidates of a repository that were checked on this machine.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use serde::Serialize;
use time::OffsetDateTime;

use yw_candidate::{CandidateId, Verdict};

use super::journal::{Journal, Journals};
use super::record::Record;
use super::words;
use crate::output::moment;

const KIB: u64 = 1024;

/// All of them.
#[derive(Serialize)]
pub(super) struct Checked {
    candidates: Vec<OneChecked>,
}

#[derive(Serialize)]
struct OneChecked {
    id: CandidateId,
    #[serde(flatten)]
    known: Known,
    /// How much room it takes.
    bytes: u64,
}

/// What can be said of a candidate.
#[derive(Serialize)]
#[serde(untagged)]
enum Known {
    Read {
        name: String,
        recipient: String,
        changes: usize,
        trials: usize,
        verdict: Option<Verdict>,
        #[serde(with = "time::serde::rfc3339::option")]
        tried_at: Option<OffsetDateTime>,
    },
    Unread {
        unread: String,
    },
}

impl Checked {
    /// Those that `journals` keep, the last one that was tried at the end.
    pub(super) fn of(journals: &Journals) -> Self {
        let mut candidates: Vec<OneChecked> = journals.all().iter().map(OneChecked::of).collect();
        candidates.sort_by_key(|one| match &one.known {
            Known::Read { tried_at, .. } => *tried_at,
            Known::Unread { .. } => None,
        });
        Self { candidates }
    }

    /// They as lines for a person.
    pub(super) fn text(&self) -> String {
        if self.candidates.is_empty() {
            return "No candidate of this repository was checked on this machine.".to_owned();
        }
        let lines: Vec<String> = self.candidates.iter().map(OneChecked::line).collect();
        lines.join("\n")
    }
}

impl OneChecked {
    fn of(journal: &Journal) -> Self {
        let known = match journal.read() {
            Some(Ok(record)) => Known::read(record),
            Some(Err(unread)) => Known::Unread {
                unread: unread.to_string(),
            },
            None => Known::Unread {
                unread: "it was just removed".to_owned(),
            },
        };
        Self {
            id: journal.id().clone(),
            known,
            bytes: size_of(journal.dir()),
        }
    }

    fn line(&self) -> String {
        let mut line = self.id.short().to_owned();
        match &self.known {
            Known::Read {
                name,
                recipient,
                changes,
                trials,
                verdict,
                tried_at,
            } => {
                let _ = write!(
                    line,
                    " {name} for {recipient}: {}",
                    in_short(verdict.as_ref())
                );
                let _ = write!(line, "; changes: {changes}, trials: {trials}");
                if let Some(at) = tried_at {
                    let _ = write!(line, ", {}", moment(*at));
                }
            }
            Known::Unread { unread } => {
                let _ = write!(line, ": {unread}");
            }
        }
        let _ = write!(line, ", {} KiB", self.bytes.div_ceil(KIB));
        line
    }
}

impl Known {
    fn read(record: Record) -> Self {
        Self::Read {
            name: record.candidate.name,
            recipient: record.candidate.recipient,
            changes: record.candidate.changes.len(),
            trials: record.trials.len(),
            verdict: record.verdict,
            tried_at: record.tried_at,
        }
    }
}

/// What came of a check, in a few words.
pub(super) fn in_short(verdict: Option<&Verdict>) -> String {
    match verdict {
        None => "not finished".to_owned(),
        Some(Verdict::Passed) => "passed".to_owned(),
        Some(Verdict::NoAnswer { .. }) => "no answer".to_owned(),
        Some(Verdict::Unsteady { .. }) => "not steady".to_owned(),
        Some(Verdict::BaseFails { .. }) => "the base fails".to_owned(),
        Some(Verdict::Broken { found, .. }) => {
            format!("broken by {}", words::listed(&found.changes))
        }
    }
}

/// How many bytes the files in `dir` have, as far as they can be read.
fn size_of(dir: &Path) -> u64 {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .map(|entry| match entry.metadata() {
            Ok(meta) if meta.is_dir() => size_of(&entry.path()),
            Ok(meta) => meta.len(),
            Err(_) => 0,
        })
        .sum()
}
