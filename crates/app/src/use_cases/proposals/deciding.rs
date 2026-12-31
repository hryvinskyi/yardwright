//! What people decide on a candidate: to propose it, to approve it, to decline it, to take it back.

use time::OffsetDateTime;

use yw_domain::ids::ProposalId;
use yw_domain::message::Importance;
use yw_domain::proposal::{Decided, Proposal, ProposalEnd, ProposalWords, ProposedCandidate};

use super::people::People;
use super::telling::{Told, tell_of, tell_who_approve};
use super::{DecidedProposal, Proposals, existing, shown};
use crate::actor::Actor;
use crate::error::{AppError, CandidateRefused};
use crate::work::Work;

impl Proposals {
    /// Proposes a candidate, and tells those who may approve it in a conversation. Nobody is told when
    /// whoever proposes is the only one who may. A candidate that is proposed already stays as it is.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Candidate`] when the project's settings do
    /// not name the recipient, when they name none and this one is only another spelling of one in use, when
    /// the candidate is proposed with something else about it, and when that is more than a proposal holds or
    /// not enough; [`AppError::Store`] when the store fails.
    pub async fn propose(
        &self,
        actor: &Actor,
        proposed: ProposedCandidate,
    ) -> Result<DecidedProposal, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let people = People::load(&mut work, &self.hot_rules).await?;
        let rule = people.rule_for(&proposed.recipient)?;
        let open = work
            .open_proposal_of(actor.project, &proposed.candidate)
            .await?;
        if let Some(open) = open {
            open.is_same_as(&proposed)
                .map_err(|reason| people.refusal(reason, &open, rule))?;
            let shown = shown(&mut work, &people, open).await?;
            let decided = Decided::Before;
            return Ok(DecidedProposal { shown, decided });
        }
        let in_use = work.recipients_in_use(actor.project).await?;
        if let Some(known) = proposed.recipient.written_otherwise(&in_use) {
            let refused = CandidateRefused::WrittenOtherwise {
                name: proposed.recipient.clone(),
                known: known.clone(),
            };
            return Err(refused.into());
        }
        let id = ProposalId(self.ids.next());
        let mut proposal =
            Proposal::new(id, proposed, actor.member, now).map_err(CandidateRefused::from)?;
        let to = people.who_approve(&proposal, rule);
        proposal.thread =
            tell_who_approve(&mut work, &*self.ids, &people, &proposal, &to, now).await?;
        work.insert_proposal(actor.project, &proposal).await?;
        let shown = shown(&mut work, &people, proposal).await?;
        work.commit(&*self.notifier).await?;
        let decided = Decided::Now;
        Ok(DecidedProposal { shown, decided })
    }

    /// Approves the proposal, so that it may be published.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when there is no such proposal;
    /// [`AppError::Candidate`] when the project's settings do not name its recipient and for what
    /// [`Proposal::approve`] refuses; [`AppError::Store`] when the store fails.
    pub async fn approve(
        &self,
        actor: &Actor,
        id: ProposalId,
    ) -> Result<DecidedProposal, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut proposal = existing(&mut work, id).await?;
        let people = People::load(&mut work, &self.hot_rules).await?;
        let rule = people.rule_for(&proposal.proposed.recipient)?;
        let member = people.asking(actor)?;
        let rights = people.rights(&proposal, rule);
        let decided = proposal
            .approve(&member, &rights, now)
            .map_err(|reason| people.refusal(reason, &proposal, rule))?;
        let told = Told {
            lead: format!(
                "{} approved it. Publish it with: yw candidate publish {}",
                member.handle,
                proposal.proposed.candidate.short()
            ),
            quoted: None,
            importance: Importance::Normal,
        };
        self.decided(work, &people, proposal, decided, told, now)
            .await
    }

    /// Declines the proposal, which closes it.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when there is no such proposal;
    /// [`AppError::Candidate`] for what [`Proposal::decline`] refuses; [`AppError::Store`] when the store
    /// fails.
    pub async fn decline(
        &self,
        actor: &Actor,
        id: ProposalId,
        why: ProposalWords,
    ) -> Result<DecidedProposal, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut proposal = existing(&mut work, id).await?;
        let people = People::load(&mut work, &self.hot_rules).await?;
        let rule = people.closing_rule_for(&proposal.proposed.recipient);
        let member = people.asking(actor)?;
        let decided = proposal
            .decline(&member, rule, why.clone(), now)
            .map_err(|reason| people.refusal(reason, &proposal, rule))?;
        let told = Told {
            lead: format!("{} declined it.", member.handle),
            quoted: Some(("Why", why.as_str().to_owned())),
            importance: Importance::Normal,
        };
        self.decided(work, &people, proposal, decided, told, now)
            .await
    }

    /// Takes the proposal back, which closes it. When its publication began, it closes as one whose end is not
    /// known, and its recipient is free for another candidate.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when there is no such proposal;
    /// [`AppError::Candidate`] for what [`Proposal::withdraw`] refuses; [`AppError::Store`] when the store
    /// fails.
    pub async fn withdraw(
        &self,
        actor: &Actor,
        id: ProposalId,
        why: Option<ProposalWords>,
    ) -> Result<DecidedProposal, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut proposal = existing(&mut work, id).await?;
        let people = People::load(&mut work, &self.hot_rules).await?;
        let rule = people.closing_rule_for(&proposal.proposed.recipient);
        let member = people.asking(actor)?;
        let decided = proposal
            .withdraw(&member, rule, why.clone(), now)
            .map_err(|reason| people.refusal(reason, &proposal, rule))?;
        let closing = proposal.closing();
        let is_untouched =
            closing.is_some_and(|one| matches!(one.end, ProposalEnd::Withdrawn { .. }));
        let lead = if is_untouched {
            format!(
                "{} withdrew it before anything was published.",
                member.handle
            )
        } else {
            format!(
                "{} closed it. Its publication began, and whether it came out is not known.",
                member.handle
            )
        };
        let told = Told {
            lead,
            quoted: why.map(|why| ("Why", why.as_str().to_owned())),
            importance: Importance::Normal,
        };
        self.decided(work, &people, proposal, decided, told, now)
            .await
    }

    /// Stores the proposal, tells its conversation and answers it, unless nothing changed.
    async fn decided(
        &self,
        mut work: Work,
        people: &People,
        proposal: Proposal,
        decided: Decided,
        told: Told,
        now: OffsetDateTime,
    ) -> Result<DecidedProposal, AppError> {
        let is_new = match decided {
            Decided::Now => true,
            Decided::Before => false,
        };
        if is_new {
            let project = work.project_id();
            work.update_proposal(project, &proposal).await?;
            tell_of(&mut work, &*self.ids, &proposal, told, now).await?;
        }
        let shown = shown(&mut work, people, proposal).await?;
        if is_new {
            work.commit(&*self.notifier).await?;
        }
        Ok(DecidedProposal { shown, decided })
    }
}
