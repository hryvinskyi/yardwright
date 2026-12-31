//! What somebody asks for in the browser to be done with candidates: the work that it is on this machine, or why
//! nothing can be begun for it.

use std::fmt;

use yw_candidate::ChangeName;
use yw_client::git_dirs::GitDirs;
use yw_domain::ids::ProposalId;
use yw_domain::proposal::{CandidateDigest, ProposedName};
use yw_domain::run::candidates::{CandidateRefusal, ChosenChanges, Retry};
use yw_run_local::{ReleaseBase, ReleaseFile, ReleaseScenario, Trees};

use super::super::checkout::git_failed;
use super::super::journal::{Journal, Journals, id_of};
use super::super::record::Record;
use super::super::release_file;
use super::processes::Process;
use super::reported::Untold;
use super::unreadable;
use super::words::words;
use super::work::Work;
use crate::commands::kept::Unread;
use crate::commands::run::{NONE_YET, run_file};
use crate::commands::said::places;
use crate::commands::trees_root::runs_root;
use crate::context::Context;
use crate::failure::Failure;
use crate::git::Git;

/// Where whoever reads that nothing was begun finds the whole reason.
const SAID_HERE: &str = "The terminal of yw run listen on that machine says why.";

/// What is asked for.
pub(super) enum Sought<'a> {
    /// To check these changes.
    Check {
        scenario: &'a ProposedName,
        changes: &'a ChosenChanges,
    },
    /// To check a candidate once more.
    Again {
        candidate: &'a CandidateDigest,
        how: &'a Retry,
    },
    /// To put it before those who may approve it.
    Propose(&'a CandidateDigest),
    /// To tell the items of the changes that break it.
    Tell(&'a CandidateDigest),
    /// To publish it, as the proposal has it that the person saw.
    Publish {
        candidate: &'a CandidateDigest,
        proposal: ProposalId,
    },
    /// To delete all that is kept of it.
    Remove(&'a CandidateDigest),
}

/// What it is called where it is said that it was not begun.
impl fmt::Display for Sought<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (what, candidate) = match self {
            Self::Check { scenario, .. } => return write!(f, "The check of {scenario}"),
            Self::Again { candidate, .. } => ("The check of", candidate),
            Self::Propose(candidate) => ("The proposal of", candidate),
            Self::Tell(candidate) => ("Telling the items of", candidate),
            Self::Publish { candidate, .. } => ("The publication of", candidate),
            Self::Remove(candidate) => ("The removal of", candidate),
        };
        write!(f, "{what} candidate {}", candidate.short())
    }
}

/// Work that can be begun.
pub(super) struct Ready {
    /// The work.
    pub(super) work: Work,
    /// What the person asked for, as something to do.
    pub(super) to_do: String,
}

/// Why nothing was begun.
pub(super) struct Unbegun {
    /// What is answered.
    pub(super) refusal: CandidateRefusal,
    /// The whole reason, for the terminal of this machine.
    pub(super) why: String,
}

impl Unbegun {
    pub(super) fn new(refusal: CandidateRefusal, why: impl Into<String>) -> Self {
        let why = why.into();
        Self { refusal, why }
    }

    /// That a `failure` kept it from being started.
    pub(super) fn not_started(failure: Failure, ctx: &Context) -> Self {
        let words = words(&failure, &places(ctx), SAID_HERE);
        Self::new(CandidateRefusal::NotStarted(words), failure.message)
    }
}

impl Sought<'_> {
    /// What the person asked for, as something to do.
    fn to_do(&self) -> String {
        match self {
            Self::Check { scenario, .. } => format!("check {scenario}"),
            Self::Again { candidate, .. } => {
                format!("check candidate {} once more", candidate.short())
            }
            Self::Propose(candidate) => format!("propose candidate {}", candidate.short()),
            Self::Tell(candidate) => {
                format!("tell the items of candidate {}", candidate.short())
            }
            Self::Publish { candidate, .. } => {
                format!("publish candidate {}", candidate.short())
            }
            Self::Remove(candidate) => format!("remove candidate {}", candidate.short()),
        }
    }

    /// The work that it is, when all that it takes is there and nothing is in its way.
    pub(super) fn work(
        &self,
        dirs: &GitDirs,
        journals: &Journals,
        ctx: &Context,
    ) -> Result<Ready, Unbegun> {
        let mut to_do = self.to_do();
        let work = match *self {
            Self::Check { scenario, changes } => {
                let scenario = scenario_called(scenario.as_str(), dirs)?;
                let changes = named(changes, &scenario, dirs);
                Work::Check {
                    changes: changes.map_err(|failure| Unbegun::not_started(failure, ctx))?,
                    scenario: scenario.name,
                }
            }
            Self::Again { candidate, how } => {
                let record = record_of(candidate, journals)?;
                let scenario = record.candidate.name.clone();
                let work = once_more(candidate, how, record)?;
                scenario_called(&scenario, dirs)?;
                work
            }
            Self::Propose(candidate) => {
                record_of(candidate, journals)?;
                let candidate = candidate.clone();
                Work::Propose { candidate }
            }
            Self::Tell(candidate) => {
                record_of(candidate, journals)?;
                let candidate = candidate.clone();
                Work::Tell { candidate }
            }
            Self::Publish {
                candidate,
                proposal,
            } => {
                let shown = record_of(candidate, journals)?.candidate;
                let scenario = scenario_called(&shown.name, dirs)?;
                if scenario.publication.is_some_and(|one| !one.from_browser) {
                    return Err(Unbegun::new(
                        CandidateRefusal::NotFromBrowser,
                        format!(
                            "{} has {} published in a terminal only. There it is: yw candidate publish {}",
                            ReleaseFile::NAME,
                            shown.name,
                            candidate.short()
                        ),
                    ));
                }
                to_do.push_str(&format!(" to {}", shown.recipient));
                let candidate = candidate.clone();
                Work::Publish {
                    candidate,
                    proposal,
                }
            }
            Self::Remove(candidate) => {
                // One that cannot be read is deleted all the same.
                kept_of(candidate, journals).map(drop)?;
                let candidate = candidate.clone();
                Work::Remove { candidate }
            }
        };
        nothing_in_the_way(&work, journals)?;
        Ok(Ready { work, to_do })
    }
}

/// The scenario called `name`.
fn scenario_called(name: &str, dirs: &GitDirs) -> Result<ReleaseScenario, Unbegun> {
    let file = release_file::read(dirs).map_err(|none| {
        let refusal = none
            .elsewhere()
            .map_or(CandidateRefusal::NoScenario, |why| unreadable(&why));
        Unbegun::new(refusal, none.failure(dirs).message)
    })?;
    release_file::named(&file, name, dirs)
        .map_err(|failure| Unbegun::new(CandidateRefusal::NoScenario, failure.message))
}

/// That nothing is at work which `work` has to wait for, and nothing was begun a moment ago that will be.
fn nothing_in_the_way(work: &Work, journals: &Journals) -> Result<(), Unbegun> {
    let is_held = work.takes_records() && journals.are_in_use();
    let others = Process::all(journals);
    let mut others = others.iter().filter(|other| other.runs());
    let why = match others.find(|other| work.waits_for(other.work(), other.candidate())) {
        Some(other) => format!(
            "this is at work already: {}. Wait for its end.",
            other.work()
        ),
        None if is_held => {
            "another candidate of this repository is being checked. Wait for it, or stop it."
                .to_owned()
        }
        None => return Ok(()),
    };
    Err(Unbegun::new(CandidateRefusal::Runs, why))
}

/// The names of the `chosen` changes; none for those that the project's command lists.
fn named(
    chosen: &ChosenChanges,
    scenario: &ReleaseScenario,
    dirs: &GitDirs,
) -> Result<Vec<ChangeName>, Failure> {
    let branches = match chosen {
        ChosenChanges::Listed => return Ok(Vec::new()),
        ChosenChanges::Branches(branches) => branches.all(),
    };
    let remote = remote_of_branches(scenario, dirs)?;
    let names = branches.iter().map(|branch| {
        let name = format!("{remote}/{branch}");
        ChangeName::parse(name.as_str()).map_err(|why| {
            Failure::config("no_change_name", format!("{name} is no change: {why}."))
        })
    });
    names.collect()
}

/// The remote whose branches runs can begin from by the run settings, or else the one that has the base of the
/// `scenario`.
fn remote_of_branches(scenario: &ReleaseScenario, dirs: &GitDirs) -> Result<String, Failure> {
    let base = match run_file(dirs) {
        Ok(file) => Some(file.settings.base),
        Err(failure) if failure.code == NONE_YET => match &scenario.base {
            ReleaseBase::Ref(name) => Some(name.clone()),
            ReleaseBase::Tag(_) => None,
        },
        Err(failure) => return Err(failure),
    };
    let checkout = dirs.work_tree();
    match base {
        Some(base) => Trees::new(checkout, &runs_root(checkout))
            .remote_of(&base)
            .map_err(|error| git_failed(&error)),
        None => Git::new(checkout).usual_remote().ok_or_else(|| {
            Failure::config(
                "no_remote",
                "Nothing says which remote has the branches: none is called origin, and there is not just one.",
            )
        }),
    }
}

/// What is kept of the `candidate`, whether it can be read or not.
fn kept_of(
    candidate: &CandidateDigest,
    journals: &Journals,
) -> Result<(Journal, Result<Record, Unread>), Unbegun> {
    let kept = id_of(candidate).ok().and_then(|id| {
        let journal = journals.journal(&id);
        let read = journal.read()?;
        Some((journal, read))
    });
    kept.ok_or_else(|| {
        Unbegun::new(
            CandidateRefusal::NoRecord,
            "nothing is kept of it here. yw candidate list names what is.",
        )
    })
}

/// The record of the `candidate`.
fn record_of(candidate: &CandidateDigest, journals: &Journals) -> Result<Record, Unbegun> {
    let (journal, read) = kept_of(candidate, journals)?;
    read.map_err(|unread| {
        let why = journal.unread(&unread).message;
        let words = Untold::from(unread).words(journal.id());
        Unbegun::new(unreadable(&words), why)
    })
}

/// One more check of the `candidate`, whose changes the `record` names.
fn once_more(candidate: &CandidateDigest, how: &Retry, record: Record) -> Result<Work, Unbegun> {
    let shown = record.candidate;
    let (goes_on, same, more) = match how {
        Retry::GoOn => (true, true, Vec::new()),
        Retry::AllOver => (false, true, Vec::new()),
        Retry::Without(places) => {
            let changes = places.all().iter().map(|place| {
                let change = shown.changes.get(usize::from(*place));
                change.map(|change| change.name.clone())
            });
            let changes: Option<Vec<ChangeName>> = changes.collect();
            let changes = changes.ok_or_else(|| {
                Unbegun::new(
                    CandidateRefusal::NotAmongThem,
                    "it has no change at one of the places that are to be left out.",
                )
            })?;
            (false, false, changes)
        }
    };
    let left_out = shown.left_out.into_iter().map(|change| change.name);
    Ok(Work::Again {
        scenario: shown.name,
        changes: record.named,
        without: left_out.chain(more).collect(),
        goes_on,
        candidate: same.then(|| candidate.clone()),
    })
}
