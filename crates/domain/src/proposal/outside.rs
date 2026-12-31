//! What is known of what the publication of a proposal did outside.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::{Proposal, ProposalState, ProposalWords, WhatItIsCalled};

/// What is known of what was done outside for an open proposal whose publication began.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoneOutside {
    /// Until when the program that was allowed to ask may still work; `None` when nobody here asked.
    #[serde(with = "time::serde::rfc3339::option")]
    pub asked_until: Option<OffsetDateTime>,
    /// What was done and is not finished, in the program's words.
    pub begun: Option<ProposalWords>,
    /// What the accepted request is called there.
    pub taken: Option<WhatItIsCalled>,
}

impl Proposal {
    /// What may have been done outside; `None` unless its publication began and did not end.
    pub fn done_outside(&self) -> Option<DoneOutside> {
        match &self.state {
            ProposalState::Publishing {
                asked_until,
                begun,
                taken,
                ..
            } => Some(DoneOutside {
                asked_until: *asked_until,
                begun: begun.clone(),
                taken: taken.clone(),
            }),
            ProposalState::Waiting | ProposalState::Approved { .. } | ProposalState::Closed(_) => {
                None
            }
        }
    }
}
