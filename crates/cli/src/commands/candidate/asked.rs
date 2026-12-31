//! What a member asks of this machine about the candidates of the checkout, and what it answers from the files
//! that `yw candidate` writes. The commands of the project and the values of variables are never part of it.

mod kept;
mod offered;
mod reported;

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

use yw_client::git_dirs::GitDirs;
use yw_domain::proposal::{CandidateDigest, ProposalWords};
use yw_domain::run::candidates::{
    CandidateAnswer, CandidateRefusal, CandidateReport, CandidateWant, CandidatesHere, RecordsPlace,
};

use super::checkout::checkout_around;
use super::journal::{Journals, id_of};
use super::release_file;
use crate::context::Context;

/// What is said of what only the terminal does.
const IN_THE_TERMINAL: &str = "The yw of this machine does not do that when it is asked from the browser. \
                               Give the command in its terminal.";

/// What the checkout of `ctx` answers to `want`. It reads files.
pub(in crate::commands) fn answered(want: &CandidateWant, ctx: &Context) -> CandidateAnswer {
    let told = match want {
        CandidateWant::Look { candidate } => {
            here(candidate.as_ref(), ctx).map(CandidateAnswer::Here)
        }
        CandidateWant::Report { candidate } => {
            report(candidate, ctx).map(|report| CandidateAnswer::Report(Box::new(report)))
        }
        // Nothing was begun from the browser, so nothing is at work under any key.
        CandidateWant::Stop { .. } => Ok(CandidateAnswer::Over),
        CandidateWant::Check { .. }
        | CandidateWant::Again { .. }
        | CandidateWant::Propose { .. }
        | CandidateWant::Publish { .. }
        | CandidateWant::Tell { .. }
        | CandidateWant::Remove { .. } => Err(CandidateRefusal::NotStarted(
            ProposalWords::of_reason(IN_THE_TERMINAL),
        )),
    };
    told.unwrap_or_else(CandidateAnswer::Refused)
}

/// What is there, with the candidate `named` too.
fn here(
    named: Option<&CandidateDigest>,
    ctx: &Context,
) -> Result<CandidatesHere, CandidateRefusal> {
    let (dirs, journals) = checkout(ctx)?;
    let file = release_file::read(&dirs);
    // Looked at before the records: what was checked until a moment ago has its verdict in them.
    let is_busy = journals.are_in_use();
    let kept = kept::kept(&journals, named, file.as_ref().ok(), is_busy);
    let place = RecordsPlace::parse(journals.place());
    Ok(CandidatesHere {
        place: place.map_err(|why| unreadable(&why.to_string()))?,
        scenarios: offered::scenarios(file.as_ref(), ctx),
        kept: kept.told,
        has_more: kept.has_more,
        processes: Vec::new(),
        is_busy_in_terminal: is_busy,
    })
}

/// What came of checking the `candidate`.
fn report(candidate: &CandidateDigest, ctx: &Context) -> Result<CandidateReport, CandidateRefusal> {
    let (_, journals) = checkout(ctx)?;
    let id = id_of(candidate).map_err(|_| CandidateRefusal::NoRecord)?;
    let journal = journals.journal(&id);
    let read = journal.read().ok_or(CandidateRefusal::NoRecord)?;
    let told = read
        .map_err(reported::Untold::from)
        .and_then(|record| reported::reported(candidate, &record, &journal, ctx));
    told.map_err(|untold| unreadable(&untold.words(&id)))
}

/// The checkout, and what is kept of its candidates.
fn checkout(ctx: &Context) -> Result<(GitDirs, Journals), CandidateRefusal> {
    let dirs = checkout_around(ctx);
    let found = dirs.and_then(|dirs| Journals::of(&dirs, ctx).map(|journals| (dirs, journals)));
    found.map_err(|failure| unreadable(&failure.message))
}

fn unreadable(why: &str) -> CandidateRefusal {
    CandidateRefusal::Unreadable(ProposalWords::of_reason(why))
}
