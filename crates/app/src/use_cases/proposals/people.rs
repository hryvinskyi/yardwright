//! Who may do what with a proposal: the members of the project as they are now, and the rules of its
//! recipients.

use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::MemberId;
use yw_domain::proposal::{
    ActingMember, Approval, ApprovalSought, Proposal, ProposalRefused, Rights,
};
use yw_domain::recipient::RecipientName;
use yw_domain::settings::{ProjectSettings, RecipientRule};

use super::NamedProposal;
use crate::actor::Actor;
use crate::error::{AppError, CandidateRefused, ProposalRefusal};
use crate::ports::StoreError;
use crate::records::MemberRecord;
use crate::work::Work;

/// The members of a project and what its settings let them do.
pub(super) struct People {
    members: Vec<MemberRecord>,
    settings: ProjectSettings,
    /// The rule of a recipient that the settings do not name.
    unnamed: RecipientRule,
}

impl People {
    pub(super) async fn load(
        work: &mut Work,
        hot_rules: &HotRuleRegistry,
    ) -> Result<Self, AppError> {
        let project = work.project_id();
        Ok(Self {
            members: work.members(project).await?,
            settings: work.project_settings(hot_rules).await?,
            unnamed: RecipientRule::default(),
        })
    }

    /// The rule for what goes to `recipient`.
    pub(super) fn rule_for(&self, recipient: &RecipientName) -> Result<&RecipientRule, AppError> {
        let rule = self.settings.recipients().rule_for(recipient);
        rule.map_err(|unknown| CandidateRefused::from(unknown).into())
    }

    /// The rule by which a proposal is closed. When the settings do not name its recipient any more, the
    /// admins do that: nothing goes there, and the proposal would stay open for good.
    pub(super) fn closing_rule_for(&self, recipient: &RecipientName) -> &RecipientRule {
        let rule = self.settings.recipients().rule_for(recipient);
        rule.unwrap_or(&self.unnamed)
    }

    fn present(&self, member: MemberId) -> Option<ActingMember<'_>> {
        let mut present = self.members.iter().filter(|one| one.is_present());
        present
            .find(|one| one.id == member)
            .map(|one| ActingMember {
                member: one.id,
                handle: &one.handle,
                role: one.role,
            })
    }

    /// Whoever asks.
    pub(super) fn asking(&self, actor: &Actor) -> Result<ActingMember<'_>, AppError> {
        self.present(actor.member).ok_or(AppError::Unauthorized)
    }

    /// What decides on a proposal with this approval.
    pub(super) fn rights<'a>(
        &'a self,
        approval: Option<Approval>,
        rule: &'a RecipientRule,
    ) -> Rights<'a> {
        let approver = approval.and_then(|approval| self.present(approval.by));
        Rights { rule, approver }
    }

    /// Whether the approval still counts that something for `recipient` has.
    pub(super) fn is_approval_standing(
        &self,
        recipient: &RecipientName,
        sought: &ApprovalSought,
    ) -> bool {
        let rule = self.rule_for(recipient).ok();
        rule.is_some_and(|rule| sought.is_standing(&self.rights(sought.approval, rule)))
    }

    /// Whether an open proposal for `recipient`, where the last publication ended at `last_end`, waits for this
    /// member. None does that can not go there any more.
    pub(super) fn waits_for(
        &self,
        member: &ActingMember<'_>,
        recipient: &RecipientName,
        last_end: Option<OffsetDateTime>,
        sought: &ApprovalSought,
    ) -> bool {
        let rule = self.rule_for(recipient).ok();
        !sought.is_overtaken(last_end)
            && rule
                .is_some_and(|rule| sought.waits_for(member, &self.rights(sought.approval, rule)))
    }

    /// The members who may approve the proposal, whoever proposed it left out where a second person is asked
    /// for.
    pub(super) fn who_approve(
        &self,
        proposal: &Proposal,
        rule: &RecipientRule,
    ) -> Vec<&MemberRecord> {
        let may = |one: &&MemberRecord| {
            one.is_present()
                && rule.may_approve(&one.handle, one.role)
                && !(rule.asks_a_second_person() && one.id == proposal.by)
        };
        self.members.iter().filter(may).collect()
    }

    /// Their handles.
    pub(super) fn approvers(&self, proposal: &Proposal, rule: &RecipientRule) -> Vec<Handle> {
        let approvers = self.who_approve(proposal, rule).into_iter();
        approvers.map(|one| one.handle.clone()).collect()
    }

    fn publishers(&self, rule: &RecipientRule) -> Vec<Handle> {
        let present = self.members.iter().filter(|one| one.is_present());
        let may = present.filter(|one| rule.may_publish(&one.handle, one.role));
        may.map(|one| one.handle.clone()).collect()
    }

    /// The handle of a member, also of one who left.
    pub(super) fn handle(&self, member: MemberId) -> Result<Handle, AppError> {
        let known = self.members.iter().find(|one| one.id == member);
        known.map(|one| one.handle.clone()).ok_or_else(|| {
            AppError::Store(StoreError::Corrupt {
                what: format!("a proposal names member {member}, who does not exist"),
            })
        })
    }

    pub(super) fn named(&self, proposal: Proposal) -> Result<NamedProposal, AppError> {
        let handle = |member: Option<MemberId>| member.map(|one| self.handle(one)).transpose();
        let closed_by = proposal.closing().map(|closing| closing.by);
        Ok(NamedProposal {
            by: self.handle(proposal.by)?,
            approved_by: handle(proposal.approval().map(|approval| approval.by))?,
            closed_by: handle(closed_by)?,
            led_by: handle(proposal.hand.as_ref().map(|held| held.by))?,
            proposal,
        })
    }

    /// The refusal of something with `proposal` and the members it is about: whom it names, and who may do what
    /// whoever asked may not. A publication in the way is the one of `proposal`.
    pub(super) fn refusal(
        &self,
        reason: ProposalRefused,
        proposal: &Proposal,
        rule: &RecipientRule,
    ) -> AppError {
        let member = match &reason {
            ProposalRefused::IsApproved { by } | ProposalRefused::ApprovalLapsed { by } => {
                Some(*by)
            }
            ProposalRefused::Runs(running) => running.led_by.as_ref().map(|leader| leader.member),
            ProposalRefused::Differs { .. }
            | ProposalRefused::NotAnApprover
            | ProposalRefused::OwnProposal
            | ProposalRefused::NotToWithdraw
            | ProposalRefused::NotAPublisher
            | ProposalRefused::NotApproved
            | ProposalRefused::AnotherWay
            | ProposalRefused::RecipientMoved { .. }
            | ProposalRefused::HandLost
            | ProposalRefused::StillAsked { .. }
            | ProposalRefused::WasTaken
            | ProposalRefused::HasBegun
            | ProposalRefused::HasGoneOn
            | ProposalRefused::NoWords
            | ProposalRefused::IsClosed => None,
        };
        let may = match &reason {
            ProposalRefused::NotAnApprover
            | ProposalRefused::OwnProposal
            | ProposalRefused::NotToWithdraw
            | ProposalRefused::NotApproved
            | ProposalRefused::ApprovalLapsed { .. } => Some(self.approvers(proposal, rule)),
            ProposalRefused::NotAPublisher => Some(self.publishers(rule)),
            ProposalRefused::Differs { .. }
            | ProposalRefused::IsApproved { .. }
            | ProposalRefused::AnotherWay
            | ProposalRefused::RecipientMoved { .. }
            | ProposalRefused::Runs(_)
            | ProposalRefused::HandLost
            | ProposalRefused::StillAsked { .. }
            | ProposalRefused::WasTaken
            | ProposalRefused::HasBegun
            | ProposalRefused::HasGoneOn
            | ProposalRefused::NoWords
            | ProposalRefused::IsClosed => None,
        };
        let member = match member.map(|one| self.handle(one)).transpose() {
            Ok(member) => member,
            Err(error) => return error,
        };
        let runs = matches!(reason, ProposalRefused::Runs(_));
        let candidate = runs.then(|| proposal.proposed.candidate.clone());
        CandidateRefused::from(ProposalRefusal {
            reason,
            member,
            candidate,
            may,
        })
        .into()
    }
}
