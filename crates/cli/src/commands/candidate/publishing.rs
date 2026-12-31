//! Publishing an approved candidate, or going on with a publication that was broken off. What is done when
//! is the work of `yw_candidate::publish`; here it is given this machine, the project's program and the server.

mod beats;
mod comparing;
mod ending;
mod ledger;
mod waiting;

use std::cell::RefCell;
use std::ffi::OsString;
use std::panic::resume_unwind;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::SystemTime;

use rand::RngExt as _;
use tokio::runtime::{Builder, Runtime};

use yw_candidate::{CandidateId, Publication, Revision};
use yw_client::api::{LeadRequest, ProposalStage, ShownProposal};
use yw_client::git_dirs::GitDirs;
use yw_domain::ids::ProposalId;
use yw_domain::proposal::{Hand, ProposalEnd, ProposedCandidate, ProposedPart, PublicationFault};
use yw_run_local::{CANDIDATE_VAR, Calling, Leave, ReleaseCalls, Trees};

use self::comparing::Comparing;
use self::ending::{ended, for_a_reason};
use self::ledger::ServerLedger;
use self::waiting::Waiting;
use super::asked::carried::carry_out;
use super::checkout::{checkout_around, git_failed};
use super::deciding::{found, not_within};
use super::journal::{Journal, Journals};
use super::proposed::{stands, with_way_back};
use super::proposing::{joined, passed, publishable};
use super::record::Record;
use crate::cli::PublishCandidateArgs;
use crate::commands::stop_signals::signals;
use crate::commands::trees_root::runs_root;
use crate::context::{Connection, Context, host_name};
use crate::failure::Failure;

/// Publishes the candidate that `args` name, and waits until its version works.
///
/// # Errors
/// A [`Failure`] when it may not be published, did not go out, or that is not known yet.
pub(super) async fn publish(args: &PublishCandidateArgs, ctx: &Context) -> Result<(), Failure> {
    let Some(asked) = &args.from.asked else {
        return publish_until(None, args, ctx);
    };
    carry_out(asked, ctx, async |stop, _| {
        publish_until(Some(stop), args, ctx)
    })
    .await
}

/// As [`publish`], until the flag `stop` is set. Without one, the signals that ask this process to end are heard
/// from when the publication is led; before that they end it at once.
fn publish_until(
    stop: Option<&Arc<AtomicBool>>,
    args: &PublishCandidateArgs,
    ctx: &Context,
) -> Result<(), Failure> {
    not_within(&[CANDIDATE_VAR], ctx)?;
    // The program holds up the thread that calls it, and what it is told in between waits for the server: a
    // runtime does not wait for itself, so this thread has one of its own.
    thread::scope(|scope| {
        let leads = scope.spawn(|| {
            let runtime = Builder::new_current_thread().enable_all().build();
            let runtime = runtime.map_err(|error| {
                let message = format!("The command could not start its runtime: {error}.");
                Failure::config("no_runtime", message)
            })?;
            from_here(&runtime, stop, args, ctx)
        });
        leads.join().unwrap_or_else(|panic| resume_unwind(panic))
    })
}

/// Goes on with the publication from wherever it is.
fn from_here(
    runtime: &Runtime,
    stop: Option<&Arc<AtomicBool>>,
    args: &PublishCandidateArgs,
    ctx: &Context,
) -> Result<(), Failure> {
    let dirs = checkout_around(ctx)?;
    let journals = Journals::of(&dirs, ctx)?;
    // One that is asked again and again and does not answer would keep the hooks from asking it.
    let connection = runtime.block_on(ctx.connect())?.forgetful();
    let shown = runtime.block_on(found(&connection, &args.candidate.id))?;
    if let Some(named) = args.proposal.filter(|named| *named != shown.proposal.id) {
        return Err(replaced(named, &shown));
    }
    if matches!(shown.proposal.state, ProposalStage::Closed) {
        return is_over(&shown, ctx);
    }
    let id = CandidateId::try_from(shown.proposal.candidate.as_str().to_owned());
    let id = id.map_err(|why| unusable(&why.to_string()))?;
    let journal = journals.journal(&id);
    let record = checked_here(&journal, &shown)?;
    let publication = Leads {
        runtime,
        connection: &connection,
        dirs: &dirs,
        journals: &journals,
        journal: &journal,
        ctx,
    };
    let published = publication.lead(&shown, &record, stop)?;
    ctx.printer.show(&published, || with_way_back(&published));
    Ok(())
}

/// What a run works with.
struct Leads<'a> {
    runtime: &'a Runtime,
    connection: &'a Connection,
    dirs: &'a GitDirs,
    journals: &'a Journals,
    journal: &'a Journal,
    ctx: &'a Context,
}

impl Leads<'_> {
    /// Leads the publication of what is `shown`, which is the candidate of the `record`, and answers the
    /// proposal when its version works. It is told to stop by the flag `told`, or else by a signal.
    fn lead(
        &self,
        shown: &ShownProposal,
        record: &Record,
        told: Option<&Arc<AtomicBool>>,
    ) -> Result<ShownProposal, Failure> {
        let ctx = self.ctx;
        let checkout = self.dirs.work_tree();
        let trees = Trees::new(checkout, &runs_root(checkout));
        let commit = match shown.proposal.state {
            ProposalStage::Waiting | ProposalStage::Approved | ProposalStage::Closed => {
                passed(record, &trees)?
            }
            // What is outside by now is looked at whatever a later check showed.
            ProposalStage::Publishing => joined(record)?,
        };
        let here = publishable(record, commit, &trees, self.dirs, ctx)?;
        is_as_checked(shown, &here.proposed)?;
        let approved = Revision::parse(shown.proposed.commit.as_str());
        let approved = approved.map_err(|why| unusable(&why.to_string()))?;

        let (stop, _heard) = match told {
            Some(stop) => (Arc::clone(stop), None),
            None => {
                let (stop, heard) = signals();
                (stop, Some(heard))
            }
        };
        let leave = Leave::default();
        let only = RefCell::new(None);
        let unknown = RefCell::new(None);
        let terminal = |name: &str| ctx.var(name).map(OsString::from);
        let calling = Calling {
            trees: &trees,
            terminal: &terminal,
            records: &self
                .journals
                .publication(self.journal.id(), shown.proposal.id),
            leave: &leave,
            clock: &SystemTime::now,
            stop: Arc::clone(&stop),
        };
        let calls = ReleaseCalls::new(&here.program, (&shown.key, &shown.proposed), calling);
        let mut calls = calls.map_err(|error| git_failed(&error))?;
        let mut comparing = Comparing {
            journals: self.journals,
            journal: self.journal,
            dirs: self.dirs,
            runtime: self.runtime,
            ctx,
            stop: &stop,
            only: &only,
            unknown: &unknown,
        };
        let mut ledger = ServerLedger {
            runtime: self.runtime,
            connection: self.connection,
            proposal: shown.proposal.id,
            lead: LeadRequest {
                hand: new_hand()?,
                way: here.program.way().digest.clone(),
            },
            host: host_name()?,
            leave: &leave,
            time: here.time,
            ctx,
            beats: None,
            recorded: None,
        };
        let mut waiting = Waiting::new(&stop, &only, here.time);
        let publication = yw_candidate::publish(
            &approved,
            &mut calls,
            &mut comparing,
            &mut ledger,
            &mut waiting,
        );
        let recorded = ledger.let_go();
        // A comparison that a person broke off says that it does not know.
        let is_broken_off =
            matches!(publication, Publication::NotCompared { .. }) && stop.load(Ordering::SeqCst);
        let publication = if is_broken_off {
            Publication::Stopped
        } else {
            publication
        };
        ended(publication, &shown.proposal).map_err(|failure| match unknown.take() {
            Some(why) if !is_broken_off => for_a_reason(failure, &why),
            Some(_) | None => failure,
        })?;
        Ok(ShownProposal {
            proposal: recorded.unwrap_or_else(|| shown.proposal.clone()),
            refused: None,
            outside: None,
            ..shown.clone()
        })
    }
}

/// That the candidate has the proposal that is `shown`, and not the one that was `named`.
fn replaced(named: ProposalId, shown: &ShownProposal) -> Failure {
    let id = shown.proposal.candidate.short();
    Failure::refused(
        "proposal_replaced",
        format!(
            "Candidate {id} has another proposal by now: {} took the place of {named}. Look at it first: \
             yw candidate proposal {id}",
            shown.proposal.id
        ),
    )
}

/// What a closed proposal says to whoever wants to publish it: that is done, or it cannot be.
fn is_over(shown: &ShownProposal, ctx: &Context) -> Result<(), Failure> {
    let proposal = &shown.proposal;
    let code = match &proposal.end {
        Some(ProposalEnd::Published { .. }) => {
            ctx.printer.show(shown, || with_way_back(shown));
            return Ok(());
        }
        Some(ProposalEnd::Failed {
            fault: PublicationFault::Told { .. } | PublicationFault::OtherCommit { .. },
        }) => "publication_failed",
        Some(
            ProposalEnd::Failed {
                fault: PublicationFault::NotKnown { .. },
            }
            | ProposalEnd::Declined { .. }
            | ProposalEnd::Withdrawn { .. },
        )
        | None => "proposal_closed",
    };
    let id = proposal.candidate.short();
    Err(Failure::refused(
        code,
        format!(
            "The proposal of candidate {id} is over: {}. To publish it, propose it again: yw candidate propose {id}",
            stands(proposal)
        ),
    ))
}

/// What this machine wrote down of the candidate that is `shown`.
fn checked_here(journal: &Journal, shown: &ShownProposal) -> Result<Record, Failure> {
    let Some(read) = journal.read() else {
        return Err(Failure::config(
            "no_candidate_record",
            format!(
                "Candidate {} was not checked on this machine, and only one that passed here is published from \
                 here. The same changes make the same candidate: yw candidate check {}",
                journal.id().short(),
                shown.proposal.name
            ),
        ));
    };
    read.map_err(|unread| journal.unread(&unread))
}

/// Refuses a proposal that says something else of the candidate than this machine, on which it is `checked`.
/// Whether this machine publishes in the way that was approved is the server's to say, by the digest of the way;
/// here it only has to be the one that was shown under that digest. The way back is not compared, for nothing
/// that is done here rests on it.
fn is_as_checked(shown: &ShownProposal, checked: &ProposedCandidate) -> Result<(), Failure> {
    let is_same_digest = shown.proposed.way.digest == checked.way.digest;
    let parts = shown.proposed.differs_from(checked).into_iter();
    let parts = parts.filter(|part| match part {
        ProposedPart::Candidate
        | ProposedPart::Recipient
        | ProposedPart::Base
        | ProposedPart::Changes
        | ProposedPart::Commit => true,
        ProposedPart::Way => is_same_digest,
        ProposedPart::WayBack => false,
    });
    let parts: Vec<&str> = parts.map(ProposedPart::name).collect();
    if parts.is_empty() {
        return Ok(());
    }
    let id = shown.proposal.candidate.short();
    Err(Failure::refused(
        "proposal_differs",
        format!(
            "What was approved is not what this machine checked as candidate {id}. These differ: {}. It is not \
             published. Take the proposal back and propose the candidate from here: yw candidate withdraw {id}",
            parts.join(", ")
        ),
    ))
}

/// What this process calls itself.
fn new_hand() -> Result<Hand, Failure> {
    let hand = format!("{:032x}", rand::rng().random::<u128>());
    Hand::parse(&hand).map_err(|why| unusable(&why.to_string()))
}

/// That the server's answer cannot be worked with, for this reason.
fn unusable(why: &str) -> Failure {
    Failure::unreachable(
        "unexpected",
        format!("The server's proposal cannot be read: {why}."),
    )
}

#[cfg(test)]
#[path = "publishing_tests.rs"]
mod tests;
