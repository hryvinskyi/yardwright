//! The publication of an approved proposal, as the process that leads it tells and asks.

use time::OffsetDateTime;

use yw_domain::ids::{MemberId, ProposalId};
use yw_domain::proposal::{
    Around, Asking, Caller, Hand, LastLive, Proposal, ProposalEnd, ProposalRefused,
    PublicationFact, Standing, WayDigest,
};
use yw_domain::session::HostName;

use super::people::People;
use super::telling::{ended, tell_of};
use super::{NamedProposal, Proposals, existing};
use crate::actor::Actor;
use crate::error::AppError;
use crate::ports::PublicationEnd;
use crate::work::Work;

/// A process that leads a publication, or wants to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leads {
    /// What it calls itself.
    pub hand: Hand,
    /// The way in which it would publish.
    pub way: WayDigest,
}

impl Proposals {
    /// Lets a process on `host` lead the publication of the proposal, and answers how far that is.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when there is no such proposal;
    /// [`AppError::Candidate`] when the project's settings do not name its recipient and for what
    /// [`Proposal::begin`] refuses; [`AppError::Store`] when the store fails.
    pub async fn begin(
        &self,
        actor: &Actor,
        id: ProposalId,
        leads: &Leads,
        host: HostName,
    ) -> Result<Standing, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut proposal = existing(&mut work, id).await?;
        let people = People::load(&mut work, &self.hot_rules).await?;
        let rule = people.rule_for(&proposal.proposed.recipient)?;
        let there = work
            .open_proposals_to(actor.project, &proposal.proposed.recipient)
            .await?;
        let others: Vec<Proposal> = there.into_iter().filter(|one| one.id != id).collect();
        let in_the_way = others
            .iter()
            .find_map(|one| one.running(now).map(|running| (one, running)));
        let around = Around {
            running: in_the_way.as_ref().map(|(_, running)| running.clone()),
            last_live: last_live(&mut work, &proposal).await?,
        };
        let caller = Caller {
            hand: &leads.hand,
            member: people.asking(actor)?,
            way: &leads.way,
        };
        let rights = people.rights(&proposal, rule);
        let standing = proposal
            .begin(&caller, host, &rights, &around, now)
            .map_err(|reason| {
                let is_another =
                    matches!(&reason, ProposalRefused::Runs(one) if one.proposal != id);
                let another = in_the_way.as_ref().filter(|_| is_another);
                people.refusal(reason, another.map_or(&proposal, |(one, _)| one), rule)
            })?;
        work.update_proposal(actor.project, &proposal).await?;
        // None of them runs, so a hand that one still has is silent. Its process may only sleep, and could
        // ask when it wakes.
        for mut other in others.into_iter().filter(|one| one.hand.is_some()) {
            other.hand = None;
            work.update_proposal(actor.project, &other).await?;
        }
        work.commit(&*self.notifier).await?;
        Ok(standing)
    }

    /// Hears that the process still works, and answers how far the publication is.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when there is no such proposal;
    /// [`AppError::Candidate`] for what [`Proposal::sign`] refuses; [`AppError::Store`] when the store
    /// fails.
    pub async fn sign(
        &self,
        actor: &Actor,
        id: ProposalId,
        hand: &Hand,
    ) -> Result<Standing, AppError> {
        self.led(actor, id, |proposal, member, now| {
            proposal.sign(hand, member, now)
        })
        .await
        .map(|(_, standing)| standing)
    }

    /// Lets the process ask the program to publish, once.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when there is no such proposal;
    /// [`AppError::Candidate`] when the project's settings do not name its recipient and for what
    /// [`Proposal::ask`] refuses; [`AppError::Store`] when the store fails.
    pub async fn ask(
        &self,
        actor: &Actor,
        id: ProposalId,
        leads: &Leads,
    ) -> Result<Asking, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut proposal = existing(&mut work, id).await?;
        let people = People::load(&mut work, &self.hot_rules).await?;
        let rule = people.rule_for(&proposal.proposed.recipient)?;
        let caller = Caller {
            hand: &leads.hand,
            member: people.asking(actor)?,
            way: &leads.way,
        };
        let rights = people.rights(&proposal, rule);
        let asking = proposal
            .ask(&caller, &rights, now)
            .map_err(|reason| people.refusal(reason, &proposal, rule))?;
        work.update_proposal(actor.project, &proposal).await?;
        work.commit(&*self.notifier).await?;
        Ok(asking)
    }

    /// Records what the process found out about the publication. When that ends it, the conversation of the
    /// proposal is told.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when there is no such proposal;
    /// [`AppError::Candidate`] for what [`Proposal::record`] refuses; [`AppError::Store`] when the store
    /// fails.
    pub async fn record(
        &self,
        actor: &Actor,
        id: ProposalId,
        hand: &Hand,
        fact: PublicationFact,
    ) -> Result<NamedProposal, AppError> {
        self.led(actor, id, |proposal, member, now| {
            proposal.record(hand, member, fact, now)
        })
        .await
        .map(|(proposal, ())| proposal)
    }

    /// Lets the process go that ends by itself, so that another one need not wait until it is silent.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when there is no such proposal;
    /// [`AppError::Store`] when the store fails.
    pub async fn let_go(&self, actor: &Actor, id: ProposalId, hand: &Hand) -> Result<(), AppError> {
        self.led(actor, id, |proposal, member, _| {
            if proposal.is_open() {
                proposal.let_go(hand, member);
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Does something with the proposal in the name of the process that leads it, stores that, and tells its
    /// conversation when it came to its end.
    async fn led<T>(
        &self,
        actor: &Actor,
        id: ProposalId,
        done: impl FnOnce(&mut Proposal, MemberId, OffsetDateTime) -> Result<T, ProposalRefused>,
    ) -> Result<(NamedProposal, T), AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut proposal = existing(&mut work, id).await?;
        let people = People::load(&mut work, &self.hot_rules).await?;
        let was_open = proposal.is_open();
        let answer = done(&mut proposal, actor.member, now).map_err(|reason| {
            let rule = people.closing_rule_for(&proposal.proposed.recipient);
            people.refusal(reason, &proposal, rule)
        })?;
        work.update_proposal(actor.project, &proposal).await?;
        if was_open && let Some(told) = ended(&proposal, people.asking(actor)?.handle.as_str()) {
            tell_of(&mut work, &*self.ids, &proposal, told, now).await?;
        }
        work.commit(&*self.notifier).await?;
        Ok((people.named(proposal)?, answer))
    }
}

/// The version that was the last to work at the recipient of the proposal.
async fn last_live(work: &mut Work, proposal: &Proposal) -> Result<Option<LastLive>, AppError> {
    let project = work.project_id();
    let recipient = &proposal.proposed.recipient;
    let last = work
        .last_ended_at(project, recipient, PublicationEnd::Published, None)
        .await?;
    let last = last.as_ref().and_then(Proposal::closing);
    Ok(last.and_then(|closing| match &closing.end {
        ProposalEnd::Published { version, .. } => Some(LastLive {
            version: version.clone(),
            at: closing.at,
        }),
        ProposalEnd::Declined { .. }
        | ProposalEnd::Withdrawn { .. }
        | ProposalEnd::Failed { .. } => None,
    }))
}
