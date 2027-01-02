//! What was begun from the browser on the candidates of a repository, and how each process stands.

use std::cmp::Reverse;
use std::fs;
use std::io;

use time::{Duration, OffsetDateTime};

use yw_candidate::CandidateId;
use yw_domain::ids::ProposalId;
use yw_domain::item::SendingKey;
use yw_domain::proposal::CandidateDigest;
use yw_domain::run::candidates::{CandidateProcess, ProcessState};

use super::super::journal::Journals;
use super::work::{AskedDir, End, Kept, Work};
use crate::commands::kept::Alone;

/// How long a process may take until it has the lock of its directory.
const ON_ITS_WAY: Duration = Duration::seconds(10);

/// What was begun, as it stands now.
pub(super) struct Process {
    kept: Kept,
    candidate: Option<CandidateDigest>,
    proposal: Option<ProposalId>,
    state: ProcessState,
    /// Its id on this machine, while it is at work.
    id: Option<i32>,
}

impl Process {
    /// What was asked for under `key`; none when nothing was begun for it.
    pub(super) fn of(journals: &Journals, key: &SendingKey) -> Option<Self> {
        let dir = AskedDir::of(journals, key);
        let kept = dir.kept().filter(Kept::is_known)?;
        // Looked at before the word: a process says its end while it has the lock.
        let is_at_work = Alone::is_held(dir.path());
        let word = dir.word();
        if word.is_none() && !dir.is_started() {
            return None;
        }
        let word = word.unwrap_or_default();
        let candidate = word.candidate.or_else(|| kept.work.candidate().cloned());
        let proposal = word.proposal.or_else(|| kept.work.proposal());
        let ago = OffsetDateTime::now_utc() - kept.began_at;
        Some(Self {
            state: state(is_at_work, word.end, ago),
            id: Alone::holder(dir.path()),
            candidate,
            proposal,
            kept,
        })
    }

    /// All of them, the last begun first.
    pub(super) fn all(journals: &Journals) -> Vec<Self> {
        let entries = fs::read_dir(journals.asked()).into_iter().flatten();
        let names = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
        let keys = names.filter_map(|name| SendingKey::parse(&name).ok());
        let mut all: Vec<Self> = keys.filter_map(|key| Self::of(journals, &key)).collect();
        all.sort_by_key(|process| Reverse(process.kept.began_at));
        all
    }

    /// Whether it is at work, or on its way to be.
    pub(super) fn runs(&self) -> bool {
        self.state == ProcessState::Runs
    }

    /// Whether it has the records of all candidates for itself, which the process `holder` has now. A
    /// publication takes them only while it compares.
    pub(super) fn has_records(&self, holder: Option<i32>) -> bool {
        self.runs() && (self.work().takes_records() || (holder.is_some() && self.id == holder))
    }

    /// The candidate, once it is known.
    pub(super) const fn candidate(&self) -> Option<&CandidateDigest> {
        self.candidate.as_ref()
    }

    /// When it began, where what was tried before counts for nothing in it.
    pub(super) fn checks_anew_since(&self) -> Option<OffsetDateTime> {
        (!self.work().goes_on()).then_some(self.kept.began_at)
    }

    /// What it does.
    pub(super) const fn work(&self) -> &Work {
        &self.kept.work
    }

    /// What a page is told of it.
    pub(super) fn told(self) -> CandidateProcess {
        CandidateProcess {
            kind: self.kept.work.kind(),
            key: self.kept.key,
            candidate: self.candidate,
            proposal: self.proposal,
            began_at: self.kept.began_at,
            state: self.state,
        }
    }
}

/// Deletes what the processes printed that worked on the candidate `id` and are over. That they were begun stays
/// known, so that nothing is begun a second time under one of their keys.
///
/// # Errors
/// The file system's failure.
pub(in super::super) fn forget_printed(id: &CandidateId, journals: &Journals) -> io::Result<()> {
    let is_of_it = |process: &Process| {
        let candidate = process.candidate();
        candidate.is_some_and(|candidate| candidate.as_str() == id.as_str())
    };
    let over = Process::all(journals).into_iter();
    for process in over.filter(|one| is_of_it(one) && !one.runs()) {
        AskedDir::of(journals, &process.kept.key).remove_output()?;
    }
    Ok(())
}

/// How a process stands that began `ago` and said that it came to this `end`, if it said so. `is_at_work` tells
/// whether it has the lock of its directory.
pub(super) fn state(is_at_work: bool, end: Option<End>, ago: Duration) -> ProcessState {
    if is_at_work {
        return ProcessState::Runs;
    }
    match end {
        Some(end) => end.into(),
        None if (Duration::ZERO..ON_ITS_WAY).contains(&ago) => ProcessState::Runs,
        None => ProcessState::Unsure { said: None },
    }
}
