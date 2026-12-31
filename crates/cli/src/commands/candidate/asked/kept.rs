//! The candidates that are kept, as a list of them in the browser tells of each.

use std::cmp::Reverse;

use yw_candidate::Verdict;
use yw_domain::proposal::CandidateDigest;
use yw_domain::run::candidates::{CandidatesHere, KeptCandidate, Standing};
use yw_domain::run::foreign_line::ForeignLine;
use yw_run_local::ReleaseFile;

use super::super::journal::{Journals, digest_of};
use super::super::record::Record;
use crate::commands::kept::Unread;

/// How many are told unasked: a record can be large, and somebody who looks at them asks every few seconds.
const NEWEST: usize = CandidatesHere::MAX_KEPT - 1;

/// What is told of those that are kept.
pub(super) struct Kept {
    /// Those that are told.
    pub(super) told: Vec<KeptCandidate>,
    /// Whether there are others.
    pub(super) has_more: bool,
}

/// The candidate that is being checked.
#[derive(Clone, Copy)]
pub(super) enum Checked<'a> {
    /// There is none.
    Nothing,
    /// This one; `None` while its changes are being put together.
    Named(Option<&'a CandidateDigest>),
    /// The one with a tree whose record was written last. A check that was killed leaves a tree in its record
    /// too, and the one at work wrote its own later.
    LastWithTree,
}

/// Those of `journals` that were written last, and the one that is `named`. `file` says which can be published,
/// and `checked` which is being checked.
pub(super) fn kept(
    journals: &Journals,
    named: Option<&CandidateDigest>,
    file: Option<&ReleaseFile>,
    checked: Checked<'_>,
) -> Kept {
    let mut chosen = journals.last_written_first();
    let mut others = chosen.split_off(NEWEST.min(chosen.len()));
    let is_named = |id: &str| named.is_some_and(|named| named.as_str() == id);
    if let Some(at) = others.iter().position(|one| is_named(one.id().as_str())) {
        chosen.push(others.remove(at));
    }
    let (mut read, mut unread) = (Vec::new(), Vec::new());
    let mut has_checked = false;
    for journal in &chosen {
        // One that was just removed is none of them any more.
        let (Some(record), Ok(candidate)) = (journal.read(), digest_of(journal.id())) else {
            continue;
        };
        match record {
            Ok(record) => {
                let is_checked = match checked {
                    Checked::Nothing => false,
                    Checked::Named(one) => one == Some(&candidate),
                    Checked::LastWithTree => !has_checked && record.tree.is_some(),
                };
                has_checked |= is_checked;
                read.push((record.began_at, told(candidate, &record, file, is_checked)));
            }
            Err(why) => unread.push(KeptCandidate::Unreadable {
                candidate,
                why: ForeignLine::of(match why {
                    Unread::Newer => "it was written down by a newer yw",
                    Unread::Broken { .. } => "it cannot be read, and yw candidate list says why",
                }),
            }),
        }
    }
    read.sort_by_key(|(began_at, _)| Reverse(*began_at));
    let read = read.into_iter().map(|(_, candidate)| candidate);
    Kept {
        told: read.chain(unread).collect(),
        has_more: !others.is_empty(),
    }
}

/// The `candidate` of the `record`.
fn told(
    candidate: CandidateDigest,
    record: &Record,
    file: Option<&ReleaseFile>,
    is_checked: bool,
) -> KeptCandidate {
    let shown = &record.candidate;
    let standing = if is_checked {
        Standing::Checking
    } else {
        standing(record.verdict.as_ref())
    };
    let scenario = file.and_then(|file| file.named(&shown.name));
    let is_publishable = scenario.is_some_and(|scenario| scenario.publication.is_some());
    KeptCandidate::Read {
        candidate,
        name: ForeignLine::of(&shown.name),
        recipient: ForeignLine::of(&shown.recipient),
        began_at: record.began_at,
        standing,
        trials: u32::try_from(record.trials.len()).unwrap_or(u32::MAX),
        most_trials: shown.most_trials,
        may_be_proposed: standing == Standing::Passed && is_publishable,
    }
}

fn standing(verdict: Option<&Verdict>) -> Standing {
    match verdict {
        None => Standing::Open,
        Some(Verdict::Passed) => Standing::Passed,
        Some(Verdict::NoAnswer { .. }) => Standing::NoAnswer,
        Some(Verdict::Unsteady { .. }) => Standing::Unsteady,
        Some(Verdict::BaseFails { .. }) => Standing::BaseFails,
        Some(Verdict::Broken { .. }) => Standing::Broken,
    }
}
