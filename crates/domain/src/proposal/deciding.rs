//! What people decide on a proposal: to approve it, to decline it, to take it back.

use time::OffsetDateTime;

use super::{
    ActingMember, Approval, Closing, Decided, DoneOutside, LastEnd, Proposal, ProposalEnd,
    ProposalRefused, ProposalState, ProposalWords, PublicationFault, Rights,
};
use crate::ids::MemberId;
use crate::settings::RecipientRule;

/// What somebody asks for who takes a proposal back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Withdrawal {
    /// Why, in their words.
    pub why: Option<ProposalWords>,
    /// What they know was done outside. Once a publication began, it is given up only by somebody who knows
    /// how far it is.
    pub outside: Option<DoneOutside>,
}

impl Proposal {
    /// Whether the approval it has still counts.
    pub fn is_approval_standing(&self, rights: &Rights<'_>) -> bool {
        self.approval_sought().is_standing(rights)
    }

    /// Approves it in the name of `member`. An approval that lapsed is replaced, also when the publication began:
    /// what was approved is the same. `last_end` is the last publication that came to its end at the recipient.
    ///
    /// # Errors
    /// [`ProposalRefused::NotAnApprover`], [`ProposalRefused::OwnProposal`],
    /// [`ProposalRefused::IsClosed`], and [`ProposalRefused::RecipientMoved`] when an approval would lead to
    /// no publication.
    pub fn approve(
        &mut self,
        member: &ActingMember<'_>,
        rights: &Rights<'_>,
        last_end: Option<&LastEnd>,
        now: OffsetDateTime,
    ) -> Result<Decided, ProposalRefused> {
        let sought = self.approval_sought();
        sought.may_come_from(member, rights.rule)?;
        let is_standing = sought.is_standing(rights);
        if !is_standing && let Some(last) = self.overtaken_by(last_end) {
            return Err(last.clone().into());
        }
        let given = Approval {
            by: member.member,
            at: now,
        };
        match &mut self.state {
            ProposalState::Waiting => {
                self.state = ProposalState::Approved {
                    approval: given,
                    refused: None,
                };
                Ok(Decided::Now)
            }
            ProposalState::Approved { .. } | ProposalState::Publishing { .. } if is_standing => {
                Ok(Decided::Before)
            }
            ProposalState::Approved { approval, .. }
            | ProposalState::Publishing { approval, .. } => {
                *approval = given;
                Ok(Decided::Now)
            }
            ProposalState::Closed(_) => Err(ProposalRefused::IsClosed),
        }
    }

    /// Declines it in the name of `member`.
    ///
    /// # Errors
    /// [`ProposalRefused::NotAnApprover`], [`ProposalRefused::IsApproved`] and
    /// [`ProposalRefused::IsClosed`].
    pub fn decline(
        &mut self,
        member: &ActingMember<'_>,
        rule: &RecipientRule,
        why: ProposalWords,
        now: OffsetDateTime,
    ) -> Result<Decided, ProposalRefused> {
        let refused = match self.may_be_declined_by(member, rule) {
            Ok(()) => {
                self.close(member, ProposalEnd::Declined { why }, now);
                return Ok(Decided::Now);
            }
            Err(refused) => refused,
        };
        let is_theirs = self.closing().is_some_and(|closing| {
            closing.by == member.member && matches!(closing.end, ProposalEnd::Declined { .. })
        });
        if is_theirs && refused == ProposalRefused::IsClosed {
            Ok(Decided::Before)
        } else {
            Err(refused)
        }
    }

    pub(super) fn may_be_declined_by(
        &self,
        member: &ActingMember<'_>,
        rule: &RecipientRule,
    ) -> Result<(), ProposalRefused> {
        if !rule.may_approve(member.handle, member.role) {
            return Err(ProposalRefused::NotAnApprover);
        }
        match &self.state {
            ProposalState::Waiting => Ok(()),
            ProposalState::Approved { approval, .. }
            | ProposalState::Publishing { approval, .. } => {
                Err(ProposalRefused::IsApproved { by: approval.by })
            }
            ProposalState::Closed(_) => Err(ProposalRefused::IsClosed),
        }
    }

    /// Takes it back in the name of `member`: whoever proposed it, or may approve it. Once a request was made
    /// outside, only the latter does that, with words, and it closes as failed: whether it came out is not
    /// known, and the recipient is free for another candidate.
    ///
    /// # Errors
    /// [`ProposalRefused::NotToWithdraw`] and [`ProposalRefused::IsClosed`]; [`ProposalRefused::Runs`]
    /// while a process leads the publication, and [`ProposalRefused::StillAsked`] while the program that was
    /// allowed to ask may still work; [`ProposalRefused::HasBegun`] when they know of no publication and one
    /// began, and [`ProposalRefused::HasGoneOn`] when they know something else of it;
    /// [`ProposalRefused::NoWords`].
    pub fn withdraw(
        &mut self,
        member: &ActingMember<'_>,
        rule: &RecipientRule,
        withdrawal: Withdrawal,
        now: OffsetDateTime,
    ) -> Result<Decided, ProposalRefused> {
        let Withdrawal { why, outside } = withdrawal;
        let is_repeated = self
            .closing()
            .is_some_and(|closing| closing.by == member.member && closing.end.is_taken_back());
        if is_repeated {
            return Ok(Decided::Before);
        }
        let is_begun = self.may_be_taken_back_by(member, rule, now)?;
        if outside != self.done_outside() {
            return Err(match outside {
                None => ProposalRefused::HasBegun,
                Some(_) => ProposalRefused::HasGoneOn,
            });
        }
        let end = if is_begun {
            let why = why.ok_or(ProposalRefused::NoWords)?;
            let fault = PublicationFault::NotKnown { why };
            ProposalEnd::Failed { fault }
        } else {
            ProposalEnd::Withdrawn { why }
        };
        self.close(member, end, now);
        Ok(Decided::Now)
    }

    /// Whether something may have been done outside, when they may.
    pub(super) fn may_be_taken_back_by(
        &self,
        member: &ActingMember<'_>,
        rule: &RecipientRule,
        now: OffsetDateTime,
    ) -> Result<bool, ProposalRefused> {
        let is_begun = match &self.state {
            ProposalState::Waiting | ProposalState::Approved { .. } => false,
            ProposalState::Publishing { .. } => true,
            ProposalState::Closed(_) => return Err(ProposalRefused::IsClosed),
        };
        let is_theirs = !is_begun && member.member == self.by;
        if !is_theirs && !rule.may_approve(member.handle, member.role) {
            return Err(ProposalRefused::NotToWithdraw);
        }
        if let Some(running) = self.running(now).filter(|one| one.led_by.is_some()) {
            return Err(ProposalRefused::Runs(running));
        }
        if let Some(seconds_left) = self.still_asked(now) {
            return Err(ProposalRefused::StillAsked { seconds_left });
        }
        Ok(is_begun)
    }

    fn close(&mut self, member: &ActingMember<'_>, end: ProposalEnd, now: OffsetDateTime) {
        self.state = self.closed(member.member, end, now);
        self.hand = None;
    }

    /// Its state when it closes in this way.
    pub(super) fn closed(
        &self,
        by: MemberId,
        end: ProposalEnd,
        now: OffsetDateTime,
    ) -> ProposalState {
        let taken = match &self.state {
            ProposalState::Publishing { taken, .. } => taken.clone(),
            ProposalState::Waiting | ProposalState::Approved { .. } | ProposalState::Closed(_) => {
                None
            }
        };
        ProposalState::Closed(Closing {
            by,
            at: now,
            approval: self.approval(),
            taken,
            end,
        })
    }
}

impl ProposalEnd {
    /// Whether a person ended it by taking it back.
    const fn is_taken_back(&self) -> bool {
        match self {
            Self::Withdrawn { .. }
            | Self::Failed {
                fault: PublicationFault::NotKnown { .. },
            } => true,
            Self::Declined { .. }
            | Self::Published { .. }
            | Self::Failed {
                fault: PublicationFault::Told { .. } | PublicationFault::OtherCommit { .. },
            } => false,
        }
    }
}
