//! Counts in a repository that a change may lower and not raise: silenced warnings, the entries of a
//! baseline, calls of something that is on its way out.
//!
//! The repository says in [`RULES`] what is counted. A change is measured against the commit it starts
//! from, and by the rules of that commit, so that no change makes room for itself: what it removes from
//! the rules still holds for it, and what it adds to them holds at once.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

mod git;
mod rules;

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use thiserror::Error;

use git::{Blobs, Repo};
pub use rules::RulesError;
use rules::{Count, Rules};

/// The file that says what is counted, at the root of the repository.
pub const RULES: &str = ".yw-ratchet.toml";

/// Why a change could not be measured.
#[derive(Debug, Error)]
pub enum RatchetError {
    /// Git could not be started.
    #[error("git could not be run: {0}")]
    NotRun(#[source] io::Error),
    /// Git refused, in its own words.
    #[error("git: {0}")]
    Git(String),
    /// Git answered something else than it documents.
    #[error("git answered what yw cannot read")]
    Answer,
    /// The revision names no commit.
    #[error("there is no commit '{0}' here")]
    NoCommit(String),
    /// The change and the revision have no commit in common.
    #[error("'{0}' and this change have no commit in common; a shallow clone may lack it")]
    NothingInCommon(String),
    /// Neither the commit nor the change says what is counted.
    #[error("there is no {RULES}, so nothing says what is counted")]
    NoRules,
    /// The rules are not what they should be.
    #[error("{RULES}{}: {error}", if *.at_the_base { " of the commit compared with" } else { "" })]
    Rules {
        /// Whether they are those of the commit compared with, rather than the change's own.
        at_the_base: bool,
        /// The rule broken.
        #[source]
        error: RulesError,
    },
    /// A file could not be read.
    #[error("{}: {error}", path.display())]
    File {
        /// The file.
        path: PathBuf,
        /// What the system said.
        #[source]
        error: io::Error,
    },
    /// The name of a file that is counted in is not UTF-8.
    #[error("the name of {0} is not UTF-8")]
    Name(String),
    /// What a count adds up is not a number.
    #[error("'{count}' adds up numbers, and {file} has '{found}' for one")]
    NotANumber {
        /// The count.
        count: String,
        /// The file.
        file: String,
        /// What stands there.
        found: String,
    },
}

/// What became of every count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    /// The commit that the change starts from.
    pub base: String,
    /// Whether the change also changes the rules it was measured by.
    pub changes_the_rules: bool,
    /// The counts, in the order of the rules.
    pub counts: Vec<Counted>,
}

impl Report {
    /// The counts that the change raises.
    pub fn grown(&self) -> impl Iterator<Item = &Counted> {
        self.counts.iter().filter(|count| count.change > 0)
    }
}

/// What became of one count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Counted {
    /// Its name in the rules.
    pub name: String,
    /// What to do instead of raising it, as the rules say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instead: Option<String>,
    /// By how much it is higher than at the base, or lower when negative.
    pub change: i64,
    /// The files in which it is another than at the base, by name.
    pub files: Vec<FileCounted>,
}

/// One count in one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileCounted {
    /// The file, relative to the root of the repository.
    pub file: String,
    /// The count at the base.
    pub before: i64,
    /// The count now.
    pub now: i64,
}

/// Measures the change that the checkout at `checkout` holds, committed or not, against the commit where
/// it left `base`.
///
/// # Errors
/// [`RatchetError`] when git, the rules or a file that is counted in cannot be read.
pub fn measure(checkout: &Path, base: &str) -> Result<Report, RatchetError> {
    let repo = Repo::of(checkout)?;
    let base = repo.start_of_change(base)?;
    let changed = repo.changed_since(&base)?;
    let mut blobs = repo.blobs()?;

    let rules_now = repo.content(RULES)?;
    let rules_before = match changed.get(RULES) {
        Some(before) => blobs.of(before.as_deref())?,
        None => rules_now.clone(),
    };
    let changes_the_rules = rules_before.is_some() && rules_before != rules_now;
    let rules = Rules::read(rules_before.as_deref()).map_err(of_rules(true))?;
    let added = Rules::read(rules_now.as_deref()).map_err(of_rules(false))?;
    let counts = rules.with_new_of(added).counts;
    if counts.is_empty() && rules_before.is_none() && rules_now.is_none() {
        return Err(RatchetError::NoRules);
    }

    let counts = measured(&repo, &mut blobs, &changed, &counts)?;
    Ok(Report {
        base,
        changes_the_rules,
        counts,
    })
}

fn of_rules(at_the_base: bool) -> impl Fn(RulesError) -> RatchetError {
    move |error| RatchetError::Rules { at_the_base, error }
}

fn measured(
    repo: &Repo,
    blobs: &mut Blobs,
    changed: &BTreeMap<String, Option<String>>,
    counts: &[Count],
) -> Result<Vec<Counted>, RatchetError> {
    let mut measured: Vec<Counted> = counts
        .iter()
        .map(|count| Counted {
            name: count.name.clone(),
            instead: count.instead.clone(),
            change: 0,
            files: Vec::new(),
        })
        .collect();
    for (file, before) in changed {
        let counted_in: Vec<_> = counts
            .iter()
            .zip(&mut measured)
            .filter(|(count, _)| count.is_in(file))
            .collect();
        if counted_in.is_empty() {
            continue;
        }
        let before = blobs.of(before.as_deref())?.unwrap_or_default();
        let now = repo.content(file)?.unwrap_or_default();
        for (count, counted) in counted_in {
            let (before, now) = (count.of(file, &before)?, count.of(file, &now)?);
            if before != now {
                counted.change += now - before;
                let file = file.clone();
                counted.files.push(FileCounted { file, before, now });
            }
        }
    }
    Ok(measured)
}
