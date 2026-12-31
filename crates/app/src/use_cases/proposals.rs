//! Candidates put before those who may approve them: what is decided on each, and how its publication is led.

mod deciding;
mod leading;
mod listing;
mod people;
mod telling;

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::event::{CandidateMoved, EventKind};
use yw_domain::handle::Handle;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{MemberId, ProposalId};
use yw_domain::proposal::{
    CandidateStart, Choices, Decided, LastEnd, Proposal, ProposalStands, ProposedCandidate,
};
use yw_domain::recipient::RecipientName;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, CandidateRefused, Missing};
use crate::ports::{Clock, EventNotifier, IdGen, ProposalsListed, PublicationEnd, Store};
use crate::public_url::PublicUrl;
use crate::work::Work;

pub use leading::Leads;
pub use listing::{OverviewedProposal, ProposalsGlance, ProposalsOverview, WaitingProposal};
use people::People;

/// The most proposals a list holds.
pub const MOST_PROPOSALS_LISTED: u32 = 200;

/// The most candidates that are named to whoever says too little of one.
const MOST_ALIKE: u32 = 10;

/// A proposal with the handles of the members it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedProposal {
    /// The proposal.
    pub proposal: Proposal,
    /// Who proposed it.
    pub by: Handle,
    /// Who approved it.
    pub approved_by: Option<Handle>,
    /// Who closed it.
    pub closed_by: Option<Handle>,
    /// Whose process leads its publication, or led it last.
    pub led_by: Option<Handle>,
}

/// One of the proposals of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedProposal {
    /// The proposal.
    pub named: NamedProposal,
    /// When the publication ended at its recipient because of which its own cannot begin any more.
    pub overtaken_at: Option<OffsetDateTime>,
}

/// A proposal with all that somebody who decides on it looks at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownProposal {
    /// The proposal.
    pub named: NamedProposal,
    /// Whether the approval it has still counts.
    pub is_approval_standing: bool,
    /// Who may approve it now; `None` when the project's settings name recipients, and not this one.
    pub approvers: Option<Vec<Handle>>,
    /// The publication that ended at its recipient since it was proposed, so that its own cannot begin.
    pub overtaken_by: Option<LastEnd>,
    /// What whoever looks at it may decide on it.
    pub choices: Choices,
    /// The last version that worked at its recipient, before this one when this one was published.
    pub last_live: Option<NamedProposal>,
    /// The publication that failed there after that, so that something else may work there.
    pub failed_since: Option<NamedProposal>,
}

/// A proposal after something was decided on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecidedProposal {
    /// As it is then.
    pub shown: ShownProposal,
    /// Whether that was decided by this call.
    pub decided: Decided,
}

/// The proposals of a project, for its people.
pub struct Proposals {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
    /// Where the pages are, for the messages that lead to one.
    public_url: Option<PublicUrl>,
}

impl Proposals {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
            public_url: deps.public_url.clone(),
        }
    }

    /// The newest proposals, at most [`MOST_PROPOSALS_LISTED`] of them.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn list(
        &self,
        actor: &Actor,
        listed: ProposalsListed,
    ) -> Result<Vec<ListedProposal>, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let people = People::load(&mut work, &self.hot_rules).await?;
        let ends = work.last_ends(actor.project).await?;
        let proposals = work
            .proposals(actor.project, listed, MOST_PROPOSALS_LISTED)
            .await?;
        let proposals = proposals.into_iter().map(|one| {
            let last_end = ends.get(&one.proposed.recipient).copied();
            let is_overtaken = one.is_open() && one.approval_sought().is_overtaken(last_end);
            Ok(ListedProposal {
                overtaken_at: last_end.filter(|_| is_overtaken),
                named: people.named(one)?,
            })
        });
        proposals.collect()
    }

    /// The proposal of the candidate that begins in this way: the open one, or else the newest.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when no such candidate was
    /// proposed; [`CandidateRefused::Ambiguous`] when several were; [`AppError::Store`] when the store
    /// fails.
    pub async fn find(
        &self,
        actor: &Actor,
        start: &CandidateStart,
    ) -> Result<ShownProposal, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let missing = || AppError::NotFound(Missing::Candidate(start.clone()));
        let candidates = work
            .candidates_starting_with(actor.project, start, MOST_ALIKE)
            .await?;
        let candidate = match candidates.as_slice() {
            [] => return Err(missing()),
            [only] => only,
            [_, _, ..] => {
                let start = start.clone();
                return Err(CandidateRefused::Ambiguous { start, candidates }.into());
            }
        };
        let proposal = work.latest_proposal_of(actor.project, candidate).await?;
        let proposal = proposal.ok_or_else(missing)?;
        let people = People::load(&mut work, &self.hot_rules).await?;
        shown(&mut work, &people, proposal, actor, self.clock.now()).await
    }

    /// The proposal of this number.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when there is none;
    /// [`AppError::Store`] when the store fails.
    pub async fn show(&self, actor: &Actor, id: ProposalId) -> Result<ShownProposal, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let proposal = existing(&mut work, id).await?;
        let people = People::load(&mut work, &self.hot_rules).await?;
        shown(&mut work, &people, proposal, actor, self.clock.now()).await
    }

    /// What was proposed of the last version that worked at `recipient`; `None` when yw knows of none.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn last_live(
        &self,
        actor: &Actor,
        recipient: &RecipientName,
    ) -> Result<Option<ProposedCandidate>, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let last = work
            .last_ended_at(actor.project, recipient, PublicationEnd::Published, None)
            .await?;
        Ok(last.map(|one| one.proposed))
    }
}

/// The proposal of this number.
async fn existing(work: &mut Work, id: ProposalId) -> Result<Proposal, AppError> {
    let project = work.project_id();
    let proposal = work.proposal(project, id).await?;
    proposal.ok_or(AppError::NotFound(Missing::Proposal(id)))
}

/// Stores the proposal after `by` did something with it that stood as `before`.
async fn keep(
    work: &mut Work,
    before: ProposalStands,
    proposal: &Proposal,
    by: MemberId,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let project = work.project_id();
    work.update_proposal(project, proposal).await?;
    log_move(work, Some(before), proposal, by, now).await
}

/// Tells the project's log where the proposal stands, unless it stands as `before`.
async fn log_move(
    work: &mut Work,
    before: Option<ProposalStands>,
    proposal: &Proposal,
    by: MemberId,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    if let Some(moved) = CandidateMoved::since(before, proposal, by) {
        work.record(now, EventKind::CandidateMoved(moved)).await?;
    }
    Ok(())
}

/// The last publication that came to its end at the recipient of the proposal.
async fn last_end(work: &mut Work, proposal: &Proposal) -> Result<Option<LastEnd>, AppError> {
    let project = work.project_id();
    let recipient = &proposal.proposed.recipient;
    let mut ended = Vec::new();
    for end in [PublicationEnd::Published, PublicationEnd::Failed] {
        ended.extend(work.last_ended_at(project, recipient, end, None).await?);
    }
    Ok(latest(&ended))
}

/// What the last of the publications left that `ended`.
fn latest<'a>(ended: impl IntoIterator<Item = &'a Proposal>) -> Option<LastEnd> {
    let ends = ended.into_iter().filter_map(Proposal::closing);
    ends.filter_map(LastEnd::of).max_by_key(|one| one.at)
}

/// The proposal with what is known around it, as `actor` looks at it.
async fn shown(
    work: &mut Work,
    people: &People,
    proposal: Proposal,
    actor: &Actor,
    now: OffsetDateTime,
) -> Result<ShownProposal, AppError> {
    let project = work.project_id();
    let recipient = &proposal.proposed.recipient;
    let closed_at = |one: &Proposal| one.closing().map(|closing| closing.at);
    let before = closed_at(&proposal);
    let last_live = work
        .last_ended_at(project, recipient, PublicationEnd::Published, before)
        .await?;
    let failed = work
        .last_ended_at(project, recipient, PublicationEnd::Failed, before)
        .await?;
    let last_end = latest(last_live.iter().chain(&failed));
    let overtaken_by = proposal.overtaken_by(last_end.as_ref()).cloned();
    let can_go_out = overtaken_by.is_none();
    let live_since = last_live.as_ref().and_then(closed_at);
    let failed_since = failed.filter(|one| closed_at(one) > live_since);
    let rule = people.rule_for(recipient).ok();
    let viewer = people.asking(actor)?;
    let rights = people.rights(proposal.approval(), people.closing_rule_for(recipient));
    Ok(ShownProposal {
        is_approval_standing: people.is_approval_standing(recipient, &proposal.approval_sought()),
        choices: proposal.choices(&viewer, &rights, can_go_out && rule.is_some(), now),
        overtaken_by,
        approvers: rule.map(|rule| people.approvers(&proposal, rule)),
        last_live: last_live.map(|one| people.named(one)).transpose()?,
        failed_since: failed_since.map(|one| people.named(one)).transpose()?,
        named: people.named(proposal)?,
    })
}

#[cfg(test)]
mod tests;
