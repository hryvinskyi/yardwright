//! What a member may decide on a proposal as it stands, by the checks that refuse the decision itself.

use time::OffsetDateTime;

use super::{
    ActingMember, Approval, HandHeld, LastEnd, Proposal, ProposalRefused, ProposalState, Rights,
};
use crate::ids::MemberId;
use crate::settings::RecipientRule;

/// What a member may decide on a proposal now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choices {
    /// Whether they may approve it, also in place of an approval that does not count any more.
    pub approve: bool,
    /// Whether they may decline it.
    pub decline: bool,
    /// Whether they may begin to publish it, or go on with what was begun.
    pub publish: bool,
    /// Whether they may take it back.
    pub take_back: TakingBack,
}

/// Whether a member may take a proposal back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakingBack {
    /// They may not, or there is nothing to take back.
    No,
    /// Nothing was asked for outside: it closes as withdrawn.
    Withdraw,
    /// Something may have been done outside: that takes words, and it closes as failed.
    GiveUp,
    /// They may as soon as nothing works on its publication any more.
    NotYet {
        /// When that is, if nothing is heard of it until then.
        until: OffsetDateTime,
    },
}

/// What tells whose approval an open proposal waits for, without what is proposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApprovalSought {
    /// Who proposed it.
    pub by: MemberId,
    /// When.
    pub at: OffsetDateTime,
    /// The approval that it has.
    pub approval: Option<Approval>,
    /// Whether its publication began.
    pub has_begun: bool,
}

impl ApprovalSought {
    /// Whether the approval that it has still counts: whoever gave it is a member, may approve by the rule as
    /// it is now, and did not approve their own where a second person is asked for.
    pub fn is_standing(&self, rights: &Rights<'_>) -> bool {
        let Some((approval, approver)) = self.approval.zip(rights.approver) else {
            return false;
        };
        approver.member == approval.by && self.may_come_from(&approver, rights.rule).is_ok()
    }

    /// Whether the open proposal waits for this member, among others.
    pub fn waits_for(&self, member: &ActingMember<'_>, rights: &Rights<'_>) -> bool {
        !self.is_standing(rights) && self.may_come_from(member, rights.rule).is_ok()
    }

    /// Whether the last publication that came to its end at the recipient did so at `last_end`, after this was
    /// proposed. Then its own cannot begin any more: what whoever proposed it knew of the recipient is not so.
    pub fn is_overtaken(&self, last_end: Option<OffsetDateTime>) -> bool {
        !self.has_begun && last_end.is_some_and(|end| end > self.at)
    }

    pub(super) fn may_come_from(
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
}

impl Proposal {
    /// What tells whose approval it waits for.
    pub const fn approval_sought(&self) -> ApprovalSought {
        ApprovalSought {
            by: self.by,
            at: self.at,
            approval: self.approval(),
            has_begun: matches!(self.state, ProposalState::Publishing { .. }),
        }
    }

    /// The `last_end` of a publication at its recipient, when that keeps its own from beginning.
    pub fn overtaken_by<'a>(&self, last_end: Option<&'a LastEnd>) -> Option<&'a LastEnd> {
        let sought = self.approval_sought();
        last_end.filter(|last| self.is_open() && sought.is_overtaken(Some(last.at)))
    }

    /// What `member` may decide on it now. When it `can_go_out` no more, because the settings do not name its
    /// recipient or something else ended there since, nobody approves or publishes it. In the first case `rights`
    /// hold the rule by which it is closed. Whether another candidate is being published to the recipient is not
    /// known here.
    pub fn choices(
        &self,
        member: &ActingMember<'_>,
        rights: &Rights<'_>,
        can_go_out: bool,
        now: OffsetDateTime,
    ) -> Choices {
        let sought = self.approval_sought();
        Choices {
            approve: can_go_out && self.is_open() && sought.waits_for(member, rights),
            decline: self.may_be_declined_by(member, rights.rule).is_ok(),
            publish: can_go_out
                && !self.is_led(now)
                && self.may_be_published_by(member, rights).is_ok(),
            take_back: self.taking_back(member, rights.rule, now),
        }
    }

    fn taking_back(
        &self,
        member: &ActingMember<'_>,
        rule: &RecipientRule,
        now: OffsetDateTime,
    ) -> TakingBack {
        match self.may_be_taken_back_by(member, rule, now) {
            Ok(true) => TakingBack::GiveUp,
            Ok(false) => TakingBack::Withdraw,
            Err(ProposalRefused::Runs(_) | ProposalRefused::StillAsked { .. }) => {
                let until = self.works_until().unwrap_or(now);
                TakingBack::NotYet { until }
            }
            Err(
                ProposalRefused::Differs { .. }
                | ProposalRefused::NotAnApprover
                | ProposalRefused::OwnProposal
                | ProposalRefused::NotToWithdraw
                | ProposalRefused::NotAPublisher
                | ProposalRefused::NotApproved
                | ProposalRefused::IsApproved { .. }
                | ProposalRefused::ApprovalLapsed { .. }
                | ProposalRefused::AnotherWay
                | ProposalRefused::RecipientMoved { .. }
                | ProposalRefused::HandLost
                | ProposalRefused::WasTaken
                | ProposalRefused::HasBegun
                | ProposalRefused::HasGoneOn
                | ProposalRefused::NoWords
                | ProposalRefused::IsClosed,
            ) => TakingBack::No,
        }
    }

    /// Until when a process or a program may work on its publication that is not heard of again.
    fn works_until(&self) -> Option<OffsetDateTime> {
        let led = self.hand.as_ref();
        let led = led.map(|held| held.seen_at + HandHeld::SILENT_FOR);
        let asked = match &self.state {
            ProposalState::Publishing { asked_until, .. } => *asked_until,
            ProposalState::Waiting | ProposalState::Approved { .. } | ProposalState::Closed(_) => {
                None
            }
        };
        led.max(asked)
    }
}
