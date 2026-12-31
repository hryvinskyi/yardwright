//! What people decide on a proposal: to approve it, to decline it, to take it back.

use time::OffsetDateTime;

use super::{
    ActingMember, Approval, Closing, Decided, Proposal, ProposalEnd, ProposalRefused,
    ProposalState, ProposalWords, PublicationFault, Rights,
};
use crate::ids::MemberId;
use crate::settings::RecipientRule;

impl Proposal {
    /// Whether the approval it has still counts: whoever gave it is a member, may approve by the rule as it is
    /// now, and did not approve their own where a second person is asked for.
    pub fn is_approval_standing(&self, rights: &Rights<'_>) -> bool {
        let Some((approval, approver)) = self.approval().zip(rights.approver) else {
            return false;
        };
        approver.member == approval.by && self.may_be_approved_by(&approver, rights.rule).is_ok()
    }

    /// Approves it in the name of `member`. An approval that lapsed is replaced, also when the publication began:
    /// what was approved is the same.
    ///
    /// # Errors
    /// [`ProposalRefused::NotAnApprover`], [`ProposalRefused::OwnProposal`] and
    /// [`ProposalRefused::IsClosed`].
    pub fn approve(
        &mut self,
        member: &ActingMember<'_>,
        rights: &Rights<'_>,
        now: OffsetDateTime,
    ) -> Result<Decided, ProposalRefused> {
        self.may_be_approved_by(member, rights.rule)?;
        let is_standing = self.is_approval_standing(rights);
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
        if !rule.may_approve(member.handle, member.role) {
            return Err(ProposalRefused::NotAnApprover);
        }
        match &self.state {
            ProposalState::Waiting => {
                self.close(member, ProposalEnd::Declined { why }, now);
                Ok(Decided::Now)
            }
            ProposalState::Approved { approval, .. }
            | ProposalState::Publishing { approval, .. } => {
                Err(ProposalRefused::IsApproved { by: approval.by })
            }
            ProposalState::Closed(closing) => {
                let is_declined = matches!(closing.end, ProposalEnd::Declined { .. });
                (is_declined && closing.by == member.member)
                    .then_some(Decided::Before)
                    .ok_or(ProposalRefused::IsClosed)
            }
        }
    }

    /// Takes it back in the name of `member`: whoever proposed it, or may approve it. Once a request was made
    /// outside, only the latter does that, with words, and it closes as failed: whether it came out is not
    /// known, and the recipient is free for another candidate.
    ///
    /// # Errors
    /// [`ProposalRefused::NotToWithdraw`] and [`ProposalRefused::IsClosed`]; [`ProposalRefused::Runs`]
    /// while a process leads the publication, [`ProposalRefused::StillAsked`] while the program that was
    /// allowed to ask may still work, and [`ProposalRefused::NoWords`].
    pub fn withdraw(
        &mut self,
        member: &ActingMember<'_>,
        rule: &RecipientRule,
        why: Option<ProposalWords>,
        now: OffsetDateTime,
    ) -> Result<Decided, ProposalRefused> {
        let is_begun = match &self.state {
            ProposalState::Waiting | ProposalState::Approved { .. } => false,
            ProposalState::Publishing { .. } => true,
            ProposalState::Closed(closing) => {
                let is_theirs = closing.by == member.member && closing.end.is_taken_back();
                return is_theirs
                    .then_some(Decided::Before)
                    .ok_or(ProposalRefused::IsClosed);
            }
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

    fn may_be_approved_by(
        &self,
        member: &ActingMember<'_>,
        rule: &RecipientRule,
    ) -> Result<(), ProposalRefused> {
        if !rule.may_approve(member.handle, member.role) {
            Err(ProposalRefused::NotAnApprover)
        } else if rule.asks_a_second_person() && member.member == self.by {
            Err(ProposalRefused::OwnProposal)
        } else {
            Ok(())
        }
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
