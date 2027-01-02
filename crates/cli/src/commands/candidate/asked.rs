//! What a member asks of this machine about the candidates of the checkout. It answers from the files that
//! `yw candidate` writes, and begins that command for what changes them. The commands of the project and the
//! values of variables are never part of it.

mod begun;
pub(super) mod carried;
mod kept;
mod offered;
pub(super) mod processes;
mod reported;
mod sought;
mod words;
mod work;

#[cfg(test)]
#[path = "asked/begun_tests.rs"]
mod begun_tests;
#[cfg(test)]
#[path = "asked/carried_tests.rs"]
mod carried_tests;
#[cfg(test)]
#[path = "asked/kept_tests.rs"]
mod kept_tests;
#[cfg(test)]
#[path = "asked/offered_tests.rs"]
mod offered_tests;
#[cfg(test)]
#[path = "asked/reported_tests.rs"]
mod reported_tests;
#[cfg(test)]
#[path = "asked/testing.rs"]
mod testing;

use std::path::PathBuf;
use std::process::Child;
use std::time::SystemTime;

use yw_client::git_dirs::GitDirs;
use yw_domain::proposal::{CandidateDigest, ProposalWords};
use yw_domain::run::candidates::{
    CandidateAnswer, CandidateRefusal, CandidateReport, CandidateWant, CandidatesHere, RecordsPlace,
};

use super::checkout::checkout_around;
use super::journal::{Journals, id_of};
use super::release_file;
use crate::context::Context;
use crate::failure::Failure;
use begun::{begin, stop};
use kept::Checked;
use processes::Process;
use reported::{Untold, reported};
use sought::Sought;

/// Something that is asked, as a listener heard it.
pub(in crate::commands) struct Heard {
    /// What is asked.
    pub(in crate::commands) want: CandidateWant,
    /// When the listener asked the server for it.
    pub(in crate::commands) asked_at: SystemTime,
    /// The program that does what takes a process of its own.
    pub(in crate::commands) program: PathBuf,
}

/// What came of something that was asked.
#[derive(Default)]
pub(in crate::commands) struct Outcome {
    /// What is answered; none when nothing can be said yet.
    pub(in crate::commands) answer: Option<CandidateAnswer>,
    /// The line for the terminal of the listener.
    pub(in crate::commands) news: Option<String>,
    /// The process that was begun.
    pub(in crate::commands) begun: Option<Child>,
}

/// What the checkout of `ctx` answers to what was `heard`, and what is begun there for it. It reads files.
pub(in crate::commands) fn answered(heard: &Heard, ctx: &Context) -> Outcome {
    let told = match &heard.want {
        CandidateWant::Look { candidate } => {
            here(candidate.as_ref(), ctx).map(CandidateAnswer::Here)
        }
        CandidateWant::Report { candidate } => {
            report(candidate, ctx).map(|report| CandidateAnswer::Report(Box::new(report)))
        }
        CandidateWant::Check {
            key,
            scenario,
            changes,
        } => return begin(key, &Sought::Check { scenario, changes }, heard, ctx),
        CandidateWant::Again {
            key,
            candidate,
            how,
        } => return begin(key, &Sought::Again { candidate, how }, heard, ctx),
        CandidateWant::Stop { key } => return stop(key, ctx),
        CandidateWant::Propose { key, candidate } => {
            return begin(key, &Sought::Propose(candidate), heard, ctx);
        }
        CandidateWant::Tell { key, candidate } => {
            return begin(key, &Sought::Tell(candidate), heard, ctx);
        }
        CandidateWant::Remove { key, candidate } => {
            return begin(key, &Sought::Remove(candidate), heard, ctx);
        }
        CandidateWant::Publish {
            key,
            candidate,
            proposal,
        } => {
            let sought = Sought::Publish {
                candidate,
                proposal: *proposal,
            };
            return begin(key, &sought, heard, ctx);
        }
    };
    Outcome {
        answer: Some(told.unwrap_or_else(CandidateAnswer::Refused)),
        ..Outcome::default()
    }
}

/// What was begun from the browser on the candidates of the checkout of `ctx` and is at work, by whichever
/// listener, in words for a list of it.
pub(in crate::commands) fn at_work(ctx: &Context) -> Vec<String> {
    let Ok((_, journals)) = checkout(ctx) else {
        return Vec::new();
    };
    let all = Process::all(&journals);
    let at_work = all.iter().filter(|process| process.runs());
    at_work.map(|process| process.work().to_string()).collect()
}

/// What is there, with the candidate `named` too.
fn here(
    named: Option<&CandidateDigest>,
    ctx: &Context,
) -> Result<CandidatesHere, CandidateRefusal> {
    let (dirs, journals) = checkout(ctx).map_err(|failure| unreadable(&failure.message))?;
    let file = release_file::read(&dirs);
    // Looked at before the records, in this order: a process has their lock only while it is at work, and what
    // was checked until a moment ago has its verdict in them.
    let mut processes = Process::all(&journals);
    let is_in_use = journals.are_in_use();
    let holder = journals.holder();
    let checked = checked(&processes, holder);
    let has_records = processes.iter().any(|one| one.has_records(holder));
    let is_busy_in_terminal = is_in_use && !has_records;
    let kept = kept::kept(&journals, named, file.as_ref().ok(), checked);
    processes.truncate(CandidatesHere::MAX_PROCESSES);
    let place = RecordsPlace::parse(journals.place());
    Ok(CandidatesHere {
        place: place.map_err(|why| unreadable(&why.to_string()))?,
        scenarios: offered::scenarios(file.as_ref(), ctx),
        kept: kept.told,
        has_more: kept.has_more,
        processes: processes.into_iter().map(Process::told).collect(),
        is_busy_in_terminal,
    })
}

/// The candidate that is being checked while the process `holder` has the records, by one of `processes` or in a
/// terminal.
fn checked(processes: &[Process], holder: Option<i32>) -> Checked<'_> {
    match processes.iter().find(|one| one.has_records(holder)) {
        Some(process) if process.work().checks().is_some() => Checked::Named {
            candidate: process.candidate(),
            anew_since: process.checks_anew_since(),
        },
        Some(_) => Checked::Nothing,
        None => holder.map_or(Checked::Nothing, Checked::By),
    }
}

/// What came of checking the `candidate`.
fn report(candidate: &CandidateDigest, ctx: &Context) -> Result<CandidateReport, CandidateRefusal> {
    let (_, journals) = checkout(ctx).map_err(|failure| unreadable(&failure.message))?;
    let id = id_of(candidate).map_err(|_| CandidateRefusal::NoRecord)?;
    let journal = journals.journal(&id);
    // Looked at before the record, as for the list.
    let processes = Process::all(&journals);
    let checked = checked(&processes, journals.holder());
    let read = journal.read().ok_or(CandidateRefusal::NoRecord)?;
    let told = read.map_err(Untold::from).and_then(|record| {
        let (record, _) = checked.known(candidate, record);
        reported(candidate, &record, &journal, ctx)
    });
    told.map_err(|untold| unreadable(&untold.words(&id)))
}

/// The checkout, and what is kept of its candidates.
fn checkout(ctx: &Context) -> Result<(GitDirs, Journals), Failure> {
    let dirs = checkout_around(ctx)?;
    let journals = Journals::of(&dirs, ctx)?;
    Ok((dirs, journals))
}

fn unreadable(why: &str) -> CandidateRefusal {
    CandidateRefusal::Unreadable(ProposalWords::of_reason(why))
}
