//! Beginning a check that is asked for in the browser as a process of its own, once for each key, and asking
//! one to stop.

use std::ffi::OsString;
use std::fmt;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::process::Child;
use std::time::SystemTime;

use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;

use yw_candidate::ChangeName;
use yw_client::git_dirs::GitDirs;
use yw_domain::item::SendingKey;
use yw_domain::proposal::{CandidateDigest, ProposedName};
use yw_domain::run::candidates::{
    CandidateAnswer, CandidateRefusal, ChosenChanges, Retry, Said, WhyCode,
};
use yw_domain::run::story::plain_line;
use yw_run_local::{ReleaseBase, ReleaseScenario, Trees};

use super::super::checkout::git_failed;
use super::super::journal::{Journals, id_of};
use super::super::release_file;
use super::processes::Process;
use super::reported::Untold;
use super::words::words;
use super::work::{AskedDir, End, Kept, Word, Work};
use super::{Heard, Outcome, checkout, unreadable};
use crate::commands::fresh::is_fresh;
use crate::commands::kept::Alone;
use crate::commands::run::{NONE_YET, run_file};
use crate::commands::said::places;
use crate::commands::trees_root::runs_root;
use crate::commands::work_dir::{clear_old, program_in};
use crate::context::Context;
use crate::failure::Failure;
use crate::git::Git;

/// Where whoever reads that a check was not begun finds the whole reason.
const SAID_HERE: &str = "The terminal of yw run listen on that machine says why.";

/// The check that is asked for.
pub(super) enum Sought<'a> {
    /// One of these changes.
    Check {
        scenario: &'a ProposedName,
        changes: &'a ChosenChanges,
    },
    /// One more of a candidate.
    Again {
        candidate: &'a CandidateDigest,
        how: &'a Retry,
    },
}

impl fmt::Display for Sought<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Check { scenario, .. } => write!(f, "{scenario}"),
            Self::Again { candidate, .. } => write!(f, "candidate {}", candidate.short()),
        }
    }
}

/// Why nothing was begun.
struct Unbegun {
    /// What is answered.
    refusal: CandidateRefusal,
    /// The whole reason, for the terminal of this machine.
    why: String,
}

impl Unbegun {
    fn new(refusal: CandidateRefusal, why: impl Into<String>) -> Self {
        let why = why.into();
        Self { refusal, why }
    }

    /// That a `failure` kept it from being started.
    fn not_started(failure: Failure, ctx: &Context) -> Self {
        let words = words(&failure, &places(ctx), SAID_HERE);
        Self::new(CandidateRefusal::NotStarted(words), failure.message)
    }
}

/// Begins the check that is `sought` under `key`, unless one was begun under it before.
pub(super) fn begin(
    key: &SendingKey,
    sought: &Sought<'_>,
    heard: &Heard,
    ctx: &Context,
) -> Outcome {
    let (answer, news, begun) = match begun(key, sought, heard, ctx) {
        Ok(None) => (CandidateAnswer::Began, None, None),
        Ok(Some(child)) => {
            let once_more = match sought {
                Sought::Check { .. } => "",
                Sought::Again { .. } => " once more",
            };
            let news = format!("You asked in the browser to check {sought}{once_more}.");
            (CandidateAnswer::Began, Some(news), Some(child))
        }
        Err(Unbegun { refusal, why }) => {
            let news = format!("The check of {sought} was not begun: {}", plain_line(&why));
            (CandidateAnswer::Refused(refusal), Some(news), None)
        }
    };
    Outcome {
        answer: Some(answer),
        news,
        begun,
    }
}

/// The process; none when one was begun under `key` before.
fn begun(
    key: &SendingKey,
    sought: &Sought<'_>,
    heard: &Heard,
    ctx: &Context,
) -> Result<Option<Child>, Unbegun> {
    let (dirs, journals) = checkout(ctx)
        .map_err(|failure| Unbegun::new(unreadable(&failure.message), failure.message))?;
    let dir = AskedDir::of(&journals, key);
    if dir.is_started() {
        return Ok(None);
    }
    if !is_fresh(heard.asked_at, SystemTime::now()) {
        return Err(Unbegun::new(
            CandidateRefusal::TooLate,
            "this machine came to it more than a minute after it asked for what there is to do. Ask again.",
        ));
    }
    let work = match sought {
        Sought::Check { scenario, changes } => {
            let scenario = scenario_called(scenario.as_str(), &dirs)?;
            nobody_checks(&journals)?;
            let changes = named(changes, &scenario, &dirs);
            Work::Check {
                changes: changes.map_err(|failure| Unbegun::not_started(failure, ctx))?,
                scenario: scenario.name,
            }
        }
        Sought::Again { candidate, how } => {
            let work = once_more(candidate, how, &journals)?;
            scenario_called(work.scenario(), &dirs)?;
            nobody_checks(&journals)?;
            work
        }
    };
    clear_old(&journals.asked(), SystemTime::now());
    let kept = Kept::now(key.clone(), work);
    started(&dir, &kept, &heard.program, dirs.work_tree()).map_err(|error| {
        let why = format!("Its process could not be started: {error}.");
        let unbegun = Unbegun::not_started(Failure::config("not_started", why), ctx);
        say_unbegun(&dir, &unbegun);
        unbegun
    })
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

/// That no candidate of the repository is being checked, and nothing was begun a moment ago that will.
fn nobody_checks(journals: &Journals) -> Result<(), Unbegun> {
    if journals.are_in_use() || Process::all(journals).iter().any(Process::runs) {
        return Err(Unbegun::new(
            CandidateRefusal::Runs,
            "another candidate of this repository is being checked. Wait for it, or stop it.",
        ));
    }
    Ok(())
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

/// One more check of the `candidate`, as its record names its changes.
fn once_more(
    candidate: &CandidateDigest,
    how: &Retry,
    journals: &Journals,
) -> Result<Work, Unbegun> {
    let none = || {
        Unbegun::new(
            CandidateRefusal::NoRecord,
            "nothing is kept of it here. yw candidate list names what is.",
        )
    };
    let id = id_of(candidate).map_err(|_| none())?;
    let journal = journals.journal(&id);
    let record = journal.read().ok_or_else(none)?.map_err(|unread| {
        let why = journal.unread(&unread).message;
        Unbegun::new(unreadable(&Untold::from(unread).words(&id)), why)
    })?;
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

/// Writes `kept` down in `dir` and begins its process, by `program` in `checkout`; none when another listener
/// was the first to begin it.
fn started(
    dir: &AskedDir,
    kept: &Kept,
    program: &Path,
    checkout: &Path,
) -> io::Result<Option<Child>> {
    // What is there comes from an attempt that began no process.
    dir.remove();
    dir.write(kept)?;
    let mut command = program_in(program, checkout, dir.output()?)?;
    let mut place = OsString::from("--asked=");
    place.push(dir.path());
    command.args(kept.work.arguments()).arg(place);
    // From here on no process is begun under this key again, whatever happens to this one.
    match dir.start() {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => return Ok(None),
        started => started?,
    }
    command.spawn().map(Some)
}

/// Says in `dir` too that nothing was begun, for whoever looks at the processes.
fn say_unbegun(dir: &AskedDir, unbegun: &Unbegun) {
    let CandidateRefusal::NotStarted(words) = &unbegun.refusal else {
        return;
    };
    let Ok(code) = WhyCode::parse("not_started") else {
        return;
    };
    let word = Word {
        candidate: None,
        end: Some(End::Refused(Said {
            code,
            words: words.clone(),
        })),
    };
    if let Err(error) = dir.say(&word) {
        tracing::debug!(%error, "that a check was not begun could not be written down");
    }
}

/// Asks the check under `key` to stop. There is no answer until it can be asked.
pub(super) fn stop(key: &SendingKey, ctx: &Context) -> Outcome {
    let Ok((_, journals)) = checkout(ctx) else {
        return Outcome::default();
    };
    let Some(check) = Process::of(&journals, key).filter(Process::runs) else {
        return Outcome {
            answer: Some(CandidateAnswer::Over),
            ..Outcome::default()
        };
    };
    let dir = AskedDir::of(&journals, key);
    let asked = Alone::holder(dir.path()).is_some_and(|process| {
        let asked = kill(Pid::from_raw(process), Signal::SIGTERM);
        asked
            .inspect_err(|error| tracing::debug!(%error, "a check could not be asked to stop"))
            .is_ok()
    });
    if !asked {
        return Outcome::default();
    }
    Outcome {
        answer: Some(CandidateAnswer::Stops),
        news: Some(format!(
            "You asked in the browser to stop the check of {}.",
            check.scenario()
        )),
        begun: None,
    }
}
