//! The server's record of a publication, as the process that leads it speaks with it.

use std::time::{Duration, SystemTime};

use tokio::runtime::Runtime;

use yw_candidate::{Asking, End, Fact, Fault, Ledger, LedgerError, Revision, Standing};
use yw_client::api::{CandidateProposal, LeadRequest};
use yw_client::{ClientError, ClientOptions};
use yw_domain::commit::CommitSha;
use yw_domain::ids::ProposalId;
use yw_domain::proposal::{self, ProposalWords, PublicationFact, WhatItIsCalled};
use yw_domain::session::HostName;
use yw_run_local::Leave;

use super::super::deciding::not_done;
use super::beats::{self, Beats};
use crate::context::{Connection, Context};
use crate::failure::{Failure, Kind, sentence};
use crate::output::took;

/// Speaks for one process about one proposal, and tells the person at the terminal what is waited for.
pub(super) struct ServerLedger<'a> {
    /// What the server is asked with.
    pub(super) runtime: &'a Runtime,
    /// The server.
    pub(super) connection: &'a Connection,
    /// Of what the publication is.
    pub(super) proposal: ProposalId,
    /// What this process calls itself, and how it would publish.
    pub(super) lead: LeadRequest,
    /// The machine.
    pub(super) host: HostName,
    /// Where the leave to call the program is put.
    pub(super) leave: &'a Leave,
    /// How long the version has to work.
    pub(super) time: Duration,
    /// The command's own surroundings.
    pub(super) ctx: &'a Context,
    /// The signs of life, from when this process leads.
    pub(super) beats: Option<Beats>,
    /// The proposal as it was after the last fact.
    pub(super) recorded: Option<CandidateProposal>,
}

impl ServerLedger<'_> {
    /// Leaves the publication to whoever goes on with it, and answers the proposal as it was after the last
    /// fact that was recorded.
    pub(super) fn let_go(mut self) -> Option<CandidateProposal> {
        drop(self.beats.take());
        let client = &self.connection.client;
        let let_go = client.let_go_of_publication(self.proposal, &self.lead.hand);
        if let Err(error) = self.runtime.block_on(let_go) {
            tracing::debug!(%error, "the publication is let go when the server hears no sign of life");
        }
        self.recorded
    }

    fn missed(&self, error: ClientError) -> LedgerError<Failure> {
        let may_pass = error.may_pass();
        let failure = not_done(self.connection, error);
        if may_pass {
            LedgerError::Silent(Failure {
                kind: Kind::Unreachable,
                ..failure
            })
        } else {
            LedgerError::Refused(failure)
        }
    }

    /// Begins to give the signs of life.
    fn watch(&self) -> Result<Beats, Failure> {
        let client = self.connection.client.separate(ClientOptions::default());
        let client = client.map_err(|error| self.connection.failed(error))?;
        let hand = self.lead.hand.clone();
        Beats::start(client, self.proposal, hand, beats::EVERY).map_err(|error| {
            Failure::config(
                "publication_not_led",
                format!("This machine gives no thread for the publication: {error}."),
            )
        })
    }
}

impl Ledger for ServerLedger<'_> {
    type Error = Failure;

    fn begin(&mut self) -> Result<Standing, LedgerError<Failure>> {
        let client = &self.connection.client;
        let begun = client.begin_publication(self.proposal, &self.lead, &self.host);
        let begun = self.runtime.block_on(begun);
        let standing = stands(begun.map_err(|error| self.missed(error))?);
        self.beats = Some(self.watch().map_err(LedgerError::Refused)?);
        if let Standing::Asked { seconds_left } = standing
            && seconds_left > 0
        {
            self.ctx.printer.note(&format!(
                "The program was let publish it before and may still work. It is not asked again for {}.",
                took(Duration::from_secs(seconds_left))
            ));
        }
        Ok(standing)
    }

    fn standing(&mut self) -> Result<Standing, LedgerError<Failure>> {
        let client = &self.connection.client;
        let standing = client.beat_publication(self.proposal, &self.lead.hand);
        let standing = self.runtime.block_on(standing);
        standing.map(stands).map_err(|error| self.missed(error))
    }

    fn ask(&mut self) -> Result<Asking, LedgerError<Failure>> {
        let asked_at = SystemTime::now();
        let client = &self.connection.client;
        let asking = client.ask_to_publish(self.proposal, &self.lead);
        let asking = self.runtime.block_on(asking);
        Ok(match asking.map_err(|error| self.missed(error))? {
            proposal::Asking::Allowed => {
                self.leave.given(asked_at);
                self.ctx
                    .printer
                    .note("The program is asked to publish it now.");
                Asking::Allowed
            }
            proposal::Asking::NotYet { seconds_left } => Asking::NotYet { seconds_left },
        })
    }

    fn record(&mut self, fact: &Fact) -> Result<(), LedgerError<Failure>> {
        let told = told(fact).map_err(LedgerError::Refused)?;
        let client = &self.connection.client;
        let recorded = client.record_publication(self.proposal, &self.lead.hand, &told);
        let recorded = self.runtime.block_on(recorded);
        self.recorded = Some(recorded.map_err(|error| self.missed(error))?.proposal);
        if let Fact::Taken { reference } = fact {
            self.ctx.printer.note(&format!(
                "The request was accepted as {reference}. Now its version has {} to work.",
                took(self.time)
            ));
        }
        Ok(())
    }
}

const fn stands(standing: proposal::Standing) -> Standing {
    match standing {
        proposal::Standing::Unasked => Standing::Unasked,
        proposal::Standing::Asked { seconds_left } => Standing::Asked { seconds_left },
        proposal::Standing::Taken => Standing::Taken,
    }
}

/// A fact as the server records it.
fn told(fact: &Fact) -> Result<PublicationFact, Failure> {
    Ok(match fact {
        Fact::Absent => PublicationFact::Absent,
        Fact::Begun { reason } => PublicationFact::Begun {
            why: words(reason)?,
        },
        Fact::Taken { reference } => PublicationFact::Taken {
            reference: called(reference)?,
        },
        Fact::Ended(End::Live {
            version,
            names_commit,
        }) => PublicationFact::Live {
            version: called(version)?,
            names_commit: *names_commit,
        },
        Fact::Ended(End::Failed(Fault::Said { reason })) => PublicationFact::Failed {
            why: words(reason)?,
        },
        Fact::Ended(End::Failed(Fault::OtherCommit { version, commit })) => {
            PublicationFact::OtherCommit {
                version: called(version)?,
                commit: commit_of(commit)?,
            }
        }
        Fact::Ended(End::Refused { reason }) => PublicationFact::Refused {
            why: words(reason)?,
        },
    })
}

fn words(text: &str) -> Result<ProposalWords, Failure> {
    ProposalWords::parse(text).map_err(|why| not_recordable(&why.to_string()))
}

fn called(text: &str) -> Result<WhatItIsCalled, Failure> {
    WhatItIsCalled::parse(text).map_err(|why| not_recordable(&why.to_string()))
}

fn commit_of(revision: &Revision) -> Result<CommitSha, Failure> {
    CommitSha::parse_full(revision.as_str()).map_err(|why| not_recordable(&why.to_string()))
}

/// That the program's answer cannot stand in the record.
fn not_recordable(why: &str) -> Failure {
    Failure::unreachable("outcome_not_recorded", sentence(why))
}

#[cfg(test)]
#[path = "ledger_tests.rs"]
mod tests;
