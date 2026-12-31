//! A candidate that is put before those who may approve it: what they approve, who did, and what became of
//! its publication.
//!
//! What is proposed never changes. Another revision of a change makes another candidate, and that one is a
//! proposal of its own that nobody approved yet. What moves is the [state](ProposalState). All of it is
//! decided by the time and the rights as they are at that moment, and both are given to each decision.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use crate::commit::CommitSha;
use crate::handle::Handle;
use crate::ids::{MemberId, ProposalId, ThreadId};
use crate::member::Role;
use crate::settings::RecipientRule;

mod choices;
mod content;
mod deciding;
mod hand;
mod left_out;
mod outside;
mod publishing;
mod standing;
mod words;

pub use choices::{ApprovalSought, Choices, TakingBack};
pub use content::{
    ByHand, ByHandFile, NotAProposal, ProposedBase, ProposedCandidate, ProposedChange,
    ProposedCheck, ProposedPart, WayToPublish,
};
pub use deciding::Withdrawal;
pub use hand::{Hand, HandHeld, Leader, NotAHand, Running};
pub use left_out::{HowLeft, LeftBase, LeftChange, LeftOut};
pub use outside::DoneOutside;
pub use publishing::{
    ASKED_FOR, Around, Asking, Caller, LONGEST_CALL, LastEnd, PublicationFact, Standing,
};
pub use standing::{ProposalPlace, ProposalStands};
pub use words::{
    CandidateDigest, CandidateStart, NotADigest, NotAProposedName, NotASetting, NotAStart,
    NotProposalWords, NotWhatItIsCalled, ProposalWords, ProposedName, ProposedSetting, WayDigest,
    WhatItIsCalled,
};

/// A candidate put before those who may approve it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// Its number.
    pub id: ProposalId,
    /// What is proposed.
    pub proposed: ProposedCandidate,
    /// Who proposed it.
    pub by: MemberId,
    /// When.
    pub at: OffsetDateTime,
    /// The conversation that tells of it. There is none when nobody else is there to decide on it, and it
    /// may be gone.
    pub thread: Option<ThreadId>,
    /// Where it stands.
    pub state: ProposalState,
    /// The process that leads its publication, or led it last.
    pub hand: Option<HandHeld>,
}

/// Where a proposal stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProposalState {
    /// Nobody decided on it yet.
    Waiting,
    /// It is approved, and nothing is asked for outside, or that is certain to have done nothing.
    Approved {
        /// By whom.
        approval: Approval,
        /// Why the last request was refused outside, when one was.
        refused: Option<ProposalWords>,
    },
    /// Something may have been done outside.
    Publishing {
        /// By whom it was approved.
        approval: Approval,
        /// Until when the program that was allowed to ask may still work; `None` when the publication was
        /// found outside and nobody here asked for it.
        asked_until: Option<OffsetDateTime>,
        /// What was done and is not finished, in the program's words.
        begun: Option<ProposalWords>,
        /// What the accepted request is called outside, once it is accepted.
        taken: Option<WhatItIsCalled>,
    },
    /// Nothing more becomes of it.
    Closed(Closing),
}

/// A person's word that this candidate may go to its recipient, in the way that is proposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    /// Whose.
    pub by: MemberId,
    /// When it was given.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// How a proposal closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closing {
    /// Who closed it, or led the publication that did.
    pub by: MemberId,
    /// When.
    pub at: OffsetDateTime,
    /// The approval that stood then.
    pub approval: Option<Approval>,
    /// What the accepted request is called outside, when one was.
    pub taken: Option<WhatItIsCalled>,
    /// In which way.
    pub end: ProposalEnd,
}

/// In which way a proposal closed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProposalEnd {
    /// Whoever may approve it does not.
    Declined {
        /// Why not.
        why: ProposalWords,
    },
    /// It was taken back before anything was done.
    Withdrawn {
        /// Why, when that was said.
        why: Option<ProposalWords>,
    },
    /// The version works there.
    Published {
        /// What it is called there.
        version: WhatItIsCalled,
        /// Whether the program told that it is made of the approved commit. It may tell no commit at all.
        names_commit: bool,
    },
    /// It came to an end, and the approved version is not known to work there.
    Failed {
        /// How that is known.
        fault: PublicationFault,
    },
}

/// How a publication failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PublicationFault {
    /// The program told so.
    Told {
        /// In these words.
        why: ProposalWords,
    },
    /// Another commit works there than the approved one.
    OtherCommit {
        /// What that version is called.
        version: WhatItIsCalled,
        /// The commit.
        #[serde(deserialize_with = "crate::commit::read_full")]
        commit: CommitSha,
    },
    /// Whether it came out cannot be found out, and a person closed it.
    NotKnown {
        /// What the person says of it.
        why: ProposalWords,
    },
}

/// A member as a [rule](RecipientRule) looks at them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActingMember<'a> {
    /// Who.
    pub member: MemberId,
    /// What they are called.
    pub handle: &'a Handle,
    /// Their role.
    pub role: Role,
}

/// What decides who may do what with a proposal, as it is now.
#[derive(Debug, Clone, Copy)]
pub struct Rights<'a> {
    /// The rule of the recipient.
    pub rule: &'a RecipientRule,
    /// Whoever approved the proposal; `None` when nobody did, and when they are no member any more.
    pub approver: Option<ActingMember<'a>>,
}

/// Whether a decision was made by this call or stood before it, as after an answer that was lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decided {
    /// By this call.
    Now,
    /// Before it, and nothing changed.
    Before,
}

/// Why something is not done with a proposal.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProposalRefused {
    /// Its candidate is proposed already, with something else about it.
    #[error("this candidate is proposed already, with another {}: withdraw that proposal first", in_a_row(.parts))]
    Differs {
        /// What is another.
        parts: Vec<ProposedPart>,
    },
    /// The recipient's rule lets others approve.
    #[error("you are not among those who may approve what goes to this recipient")]
    NotAnApprover,
    /// The recipient asks for a second person.
    #[error("this recipient asks for a second person: whoever proposes does not approve")]
    OwnProposal,
    /// It is somebody else's, and the recipient's rule lets others decide on it.
    #[error("only whoever proposed it, or may approve it, takes it back")]
    NotToWithdraw,
    /// The recipient's rule lets others publish.
    #[error("you are not among those who may publish to this recipient")]
    NotAPublisher,
    /// Nobody approved it yet.
    #[error("it is not approved")]
    NotApproved,
    /// It is approved, so it is not declined any more.
    #[error("it is approved already: withdraw it to take that back")]
    IsApproved {
        /// By whom.
        by: MemberId,
    },
    /// Whoever approved it may not do that any more.
    #[error("whoever approved it may not do that any more: somebody else has to approve it")]
    ApprovalLapsed {
        /// Who approved it.
        by: MemberId,
    },
    /// The program, its settings or the variables it gets are not the approved ones.
    #[error(
        "the program, its settings or the names of its variables are not those that were approved: bring \
         those back, or withdraw the proposal and propose again"
    )]
    AnotherWay,
    /// The publication of another candidate came to its end at the recipient after this one was proposed.
    #[error(
        "another candidate was published to this recipient, or failed there, after this one was proposed: \
         withdraw it and propose again, so that the way back is the right one"
    )]
    RecipientMoved {
        /// What the version is called that works there since; `None` when that is not known.
        version: Option<WhatItIsCalled>,
        /// When it ended.
        at: OffsetDateTime,
    },
    /// Something is published to the recipient already.
    #[error("something is being published to this recipient")]
    Runs(Running),
    /// The process does not lead the publication any more.
    #[error("another process leads this publication now")]
    HandLost,
    /// A program that was allowed to ask may still work.
    #[error(
        "a program that was allowed to publish may still work, for {seconds_left} more seconds at most"
    )]
    StillAsked {
        /// For how long.
        seconds_left: u64,
    },
    /// The request was accepted outside, and that is not taken back.
    #[error("the request was accepted already")]
    WasTaken,
    /// Its publication began, and whoever takes it back does not say that they know.
    #[error("its publication began in the meantime: look at it again before you give it up")]
    HasBegun,
    /// Something else is known of its publication than whoever gives it up says.
    #[error("its publication went on in the meantime: look at it again before you give it up")]
    HasGoneOn,
    /// To close a publication that began takes words.
    #[error("the publication began: say what is known of it")]
    NoWords,
    /// It is closed.
    #[error("the proposal is closed")]
    IsClosed,
}

fn in_a_row(parts: &[ProposedPart]) -> String {
    let names: Vec<&str> = parts.iter().map(|part| part.name()).collect();
    names.join(", ")
}

impl Proposal {
    /// A proposal of `proposed` made `now`.
    ///
    /// # Errors
    /// [`NotAProposal`] when that is more than a proposal holds, or not enough.
    pub fn new(
        id: ProposalId,
        proposed: ProposedCandidate,
        by: MemberId,
        now: OffsetDateTime,
    ) -> Result<Self, NotAProposal> {
        proposed.holds()?;
        Ok(Self {
            id,
            proposed,
            by,
            at: now,
            thread: None,
            state: ProposalState::Waiting,
            hand: None,
        })
    }

    /// What tells its publication from every other. It stays the same as long as the proposal does.
    pub fn key(&self) -> String {
        format!("{}-{}", self.proposed.candidate.short(), self.id)
    }

    /// Whether it still can come to something.
    pub const fn is_open(&self) -> bool {
        match self.state {
            ProposalState::Waiting
            | ProposalState::Approved { .. }
            | ProposalState::Publishing { .. } => true,
            ProposalState::Closed(_) => false,
        }
    }

    /// The approval it has or had.
    pub const fn approval(&self) -> Option<Approval> {
        match &self.state {
            ProposalState::Waiting => None,
            ProposalState::Approved { approval, .. }
            | ProposalState::Publishing { approval, .. } => Some(*approval),
            ProposalState::Closed(closing) => closing.approval,
        }
    }

    /// How it closed, when it did.
    pub const fn closing(&self) -> Option<&Closing> {
        match &self.state {
            ProposalState::Closed(closing) => Some(closing),
            ProposalState::Waiting
            | ProposalState::Approved { .. }
            | ProposalState::Publishing { .. } => None,
        }
    }

    /// Whether this open proposal is the one that a new one of its candidate would be.
    ///
    /// # Errors
    /// [`ProposalRefused::Differs`] with what is another.
    pub fn is_same_as(&self, proposed: &ProposedCandidate) -> Result<(), ProposalRefused> {
        let parts = self.proposed.differs_from(proposed);
        if parts.is_empty() {
            Ok(())
        } else {
            Err(ProposalRefused::Differs { parts })
        }
    }
}

#[cfg(test)]
mod tests;

/// How many whole seconds are left until `until`; a part of one counts as one.
fn seconds_left(until: OffsetDateTime, now: OffsetDateTime) -> u64 {
    let left = until - now;
    let begun = i64::from(left.subsec_nanoseconds() > 0);
    u64::try_from(left.whole_seconds() + begun).unwrap_or(0)
}
