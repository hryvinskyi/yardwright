//! Where this machine keeps what it knows of the candidates of a repository. All worktrees of the repository
//! share it, and only its user may read it.

use std::cmp::Reverse;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use yw_candidate::{CandidateId, NotAnId};
use yw_client::git_dirs::GitDirs;
use yw_client::private_file::{self, Principal};
use yw_domain::ids::ProposalId;
use yw_domain::proposal::{CandidateDigest, NotADigest};

use super::record::{Record, VERSION};
use crate::commands::kept::{self, Alone, Unread, key_of};
use crate::context::Context;
use crate::failure::Failure;

const RECORD: &str = "candidate.json";

/// The id that is called `digest` where it is told: the same digits.
pub(super) fn id_of(digest: &CandidateDigest) -> Result<CandidateId, NotAnId> {
    CandidateId::try_from(digest.as_str().to_owned())
}

/// What the candidate `id` is called where it is told: the same digits.
pub(super) fn digest_of(id: &CandidateId) -> Result<CandidateDigest, NotADigest> {
    CandidateDigest::parse(id.as_str())
}

/// What is kept of the candidates of one repository.
pub(super) struct Journals {
    place: String,
    dir: PathBuf,
    principal: Principal,
}

/// What is kept of one candidate.
pub(super) struct Journal {
    id: CandidateId,
    dir: PathBuf,
    principal: Principal,
}

impl Journals {
    /// Those of the repository of `dirs`.
    ///
    /// # Errors
    /// A [`Failure`] when the machine names no place for them.
    pub(super) fn of(dirs: &GitDirs, ctx: &Context) -> Result<Self, Failure> {
        let place = dirs.common_dir();
        let place = place.canonicalize().unwrap_or_else(|_| place.to_owned());
        let place = key_of(&place);
        Ok(Self {
            dir: ctx.locations()?.state_dir().join("candidates").join(&place),
            place,
            principal: Principal::from_env(&|name| ctx.var(name)),
        })
    }

    /// What tells their place from that of another repository on this machine.
    pub(super) fn place(&self) -> &str {
        &self.place
    }

    /// Whether a process checks one of them now, or has all of them for itself for another reason.
    pub(super) fn are_in_use(&self) -> bool {
        Alone::is_held(&self.dir)
    }

    /// The id of the process that has them for itself now; none when no process does.
    pub(super) fn holder(&self) -> Option<i32> {
        Alone::holder(&self.dir)
    }

    /// Has this process be the only one that checks a candidate here.
    ///
    /// # Errors
    /// A [`Failure`] when another one does, or nothing can be written.
    pub(super) fn only_check(&self) -> Result<Alone, Failure> {
        let alone = Alone::in_dir(&self.dir).map_err(|error| not_kept(&error))?;
        alone.ok_or_else(|| {
            Failure::refused(
                "candidate_check_runs",
                "Another candidate of this repository is being checked. Wait for it, or stop it.",
            )
        })
    }

    /// The directory of what was begun from the browser, each by its key.
    pub(super) fn asked(&self) -> PathBuf {
        self.dir.join("asked")
    }

    /// The file whose lock a listener has while it begins something.
    pub(super) fn beginning(&self) -> PathBuf {
        self.dir.join("beginning")
    }

    /// What is kept of the candidate called `id`, if anything is.
    pub(super) fn journal(&self, id: &CandidateId) -> Journal {
        Journal {
            id: id.clone(),
            dir: self.dir.join(id.as_str()),
            principal: self.principal.clone(),
        }
    }

    /// The directory for what the program that publishes the candidate `id` is asked and answers, for the
    /// `proposal`. It stays when the candidate is removed.
    pub(super) fn publication(&self, id: &CandidateId, proposal: ProposalId) -> PathBuf {
        let name = format!("{}-{proposal}", id.short());
        self.publications().join(name)
    }

    /// Whether the program that publishes was asked something of the candidate `id` here.
    pub(super) fn was_published_from_here(&self, id: &CandidateId) -> bool {
        let start = format!("{}-", id.short());
        let entries = fs::read_dir(self.publications()).into_iter().flatten();
        let mut names = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
        names.any(|name| name.starts_with(&start))
    }

    fn publications(&self) -> PathBuf {
        self.dir.join("publications")
    }

    /// Everything that is kept, by the candidates' names.
    pub(super) fn all(&self) -> Vec<Journal> {
        let entries = fs::read_dir(&self.dir).into_iter().flatten();
        let names = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
        let mut ids: Vec<CandidateId> = names
            .filter_map(|name| CandidateId::try_from(name).ok())
            .collect();
        ids.sort_by(|one, other| one.as_str().cmp(other.as_str()));
        let kept = ids.iter().map(|id| self.journal(id));
        kept.filter(|journal| journal.record_file().is_file())
            .collect()
    }

    /// Everything that is kept, that whose record was written last first. No record is read for it.
    pub(super) fn last_written_first(&self) -> Vec<Journal> {
        let mut all = self.all();
        all.sort_by_cached_key(|journal| Reverse(journal.written_at()));
        all
    }

    /// The one whose name begins with `start`.
    ///
    /// # Errors
    /// A [`Failure`] when there is none, or more than one.
    pub(super) fn beginning_with(&self, start: &str) -> Result<Journal, Failure> {
        let mut fitting = self.all();
        fitting.retain(|journal| journal.id.as_str().starts_with(start));
        if fitting.len() > 1 {
            let names: Vec<&str> = fitting.iter().map(|one| one.id.short()).collect();
            return Err(Failure::config(
                "candidate_ambiguous",
                format!(
                    "{start} begins the name of more than one candidate: {}.",
                    names.join(", ")
                ),
            ));
        }
        fitting.pop().ok_or_else(|| none_kept(start))
    }
}

impl Journal {
    /// What the candidate is known by.
    pub(super) fn id(&self) -> &CandidateId {
        &self.id
    }

    /// Where all that is kept of it is.
    pub(super) fn dir(&self) -> &Path {
        &self.dir
    }

    fn record_file(&self) -> PathBuf {
        self.dir.join(RECORD)
    }

    /// When its record was written; none when the system does not say.
    fn written_at(&self) -> Option<SystemTime> {
        fs::metadata(self.record_file()).ok()?.modified().ok()
    }

    /// The directory `name` of what the commands of its trials print.
    pub(super) fn outputs(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// What is written down; none when nothing is.
    pub(super) fn read(&self) -> Option<Result<Record, Unread>> {
        kept::read(&self.record_file(), VERSION, &self.principal)
    }

    /// What is written down.
    ///
    /// # Errors
    /// A [`Failure`] when nothing is, or it cannot be read.
    pub(super) fn record(&self) -> Result<Record, Failure> {
        let read = self.read().ok_or_else(|| none_kept(self.id.short()))?;
        read.map_err(|unread| self.unread(&unread))
    }

    /// Deletes all that is kept of the candidate, the record last: as long as that is there, the rest can be
    /// named and deleted.
    ///
    /// # Errors
    /// Something cannot be deleted.
    pub(super) fn remove(&self) -> io::Result<()> {
        kept::remove_with_last(&self.dir, RECORD)
    }

    /// Writes `record` down.
    ///
    /// # Errors
    /// It cannot be written.
    pub(super) fn write(&self, record: &Record) -> io::Result<()> {
        let text = serde_json::to_string_pretty(record)?;
        private_file::write(&self.record_file(), &text, &self.principal).map_err(io::Error::other)
    }

    /// That nothing can be done with the candidate, because its record is `unread`.
    pub(super) fn unread(&self, unread: &Unread) -> Failure {
        let id = self.id.short();
        match unread {
            Unread::Newer => Failure::config(
                "newer_candidate_record",
                format!(
                    "Candidate {id} was checked by a newer yw. Update yw to read what came of it."
                ),
            ),
            Unread::Broken { .. } => unreadable(format!(
                "What is kept of candidate {id} is lost: {unread}. yw candidate remove {id} deletes it, and then the candidate can be checked again."
            ))
            .telling(broken(&self.id)),
        }
    }
}

/// What is told elsewhere of a record that is not what yw writes. It quotes nothing of it.
pub(super) fn broken(id: &CandidateId) -> String {
    let id = id.short();
    format!("What is kept of candidate {id} cannot be read. yw candidate report {id} says why.")
}

/// That a record says what no yw would have written, as `message` tells.
pub(super) fn unreadable(message: String) -> Failure {
    Failure::config("candidate_record_unreadable", message)
}

fn none_kept(start: &str) -> Failure {
    Failure::config(
        "no_candidate_record",
        format!(
            "No candidate that was checked here begins with {start}. yw candidate list names them."
        ),
    )
}

/// That the results of trials would be lost.
pub(super) fn not_kept(error: &io::Error) -> Failure {
    Failure::config(
        "candidate_not_kept",
        format!("What the trials show cannot be written down: {error}."),
    )
}
