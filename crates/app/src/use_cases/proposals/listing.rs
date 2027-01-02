//! What the pages show of the proposals: all of them in order, and whether some wait for whoever looks.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::ids::ProposalId;
use yw_domain::proposal::{ActingMember, CandidateDigest, Proposal};
use yw_domain::recipient::RecipientName;

use super::people::People;
use super::{MOST_PROPOSALS_LISTED, NamedProposal, Proposals, existing};
use crate::actor::Actor;
use crate::error::AppError;
use crate::ports::{OpenProposal, ProposalsListed};
use crate::work::Work;

/// The proposals of a project as somebody looks at them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalsOverview {
    /// Those that can still come to something: first those that wait for whoever looks, then the others, the
    /// newest first in both. At most [`MOST_PROPOSALS_LISTED`].
    pub open: Vec<OverviewedProposal>,
    /// Whether more of them are open than are here.
    pub has_more_open: bool,
    /// Those that closed, the last first.
    pub closed: Vec<NamedProposal>,
    /// Whether more of them closed than are here.
    pub has_more_closed: bool,
}

/// An open proposal among others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverviewedProposal {
    /// The proposal.
    pub named: NamedProposal,
    /// Whether the approval it has still counts.
    pub is_approval_standing: bool,
    /// Whether another publication ended at its recipient since it was proposed, so that its own cannot begin.
    pub is_overtaken: bool,
    /// Whether whoever looks may approve it, and nobody did.
    pub waits_for_viewer: bool,
}

/// What the frame of every page tells of the proposals.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProposalsGlance {
    /// Whether the project ever had one that is still kept.
    pub has_any: bool,
    /// Those that wait for the approval of whoever looks, the oldest first.
    pub waiting: Vec<WaitingProposal>,
}

/// A proposal that waits for an approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingProposal {
    /// Its number.
    pub id: ProposalId,
    /// The candidate.
    pub candidate: CandidateDigest,
    /// Where it is to go.
    pub recipient: RecipientName,
    /// Who proposed it.
    pub by: Handle,
    /// When.
    pub at: OffsetDateTime,
}

impl Proposals {
    /// The proposals in the order in which they matter to `actor`, `most_closed` of those that closed, and at
    /// most [`MOST_PROPOSALS_LISTED`].
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn overview(
        &self,
        actor: &Actor,
        most_closed: u32,
    ) -> Result<ProposalsOverview, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let people = People::load(&mut work, &self.hot_rules).await?;
        let viewer = people.asking(actor)?;
        let ends = work.last_ends(actor.project).await?;
        let mut brief: Vec<(bool, OpenProposal)> = work
            .open_proposals_in_brief(actor.project)
            .await?
            .into_iter()
            .map(|one| (waits(&people, &viewer, &ends, &one), one))
            .collect();
        brief.sort_by_key(|(waits, one)| (!waits, Reverse(one.id)));
        let newest = work
            .proposals(actor.project, ProposalsListed::Open, MOST_PROPOSALS_LISTED)
            .await?;
        let mut newest: BTreeMap<ProposalId, Proposal> =
            newest.into_iter().map(|one| (one.id, one)).collect();
        let at_most = usize::try_from(MOST_PROPOSALS_LISTED).unwrap_or(usize::MAX);
        let has_more_open = brief.len() > at_most;
        let mut open = Vec::with_capacity(brief.len().min(at_most));
        for (waits_for_viewer, one) in brief.into_iter().take(at_most) {
            let proposal = match newest.remove(&one.id) {
                Some(proposal) => proposal,
                None => existing(&mut work, one.id).await?,
            };
            let last_end = ends.get(&one.recipient).copied();
            open.push(OverviewedProposal {
                is_approval_standing: people.is_approval_standing(&one.recipient, &one.sought),
                is_overtaken: one.sought.is_overtaken(last_end),
                waits_for_viewer,
                named: people.named(proposal)?,
            });
        }

        let most = most_closed.min(MOST_PROPOSALS_LISTED);
        let mut closed = work
            .proposals(actor.project, ProposalsListed::Closed, most + 1)
            .await?;
        let has_more_closed = closed.len() > usize::try_from(most).unwrap_or(usize::MAX);
        if has_more_closed {
            closed.pop();
        }
        let closed = closed.into_iter().map(|one| people.named(one));
        Ok(ProposalsOverview {
            open,
            has_more_open,
            closed: closed.collect::<Result<_, _>>()?,
            has_more_closed,
        })
    }

    /// Those of these candidates that were published.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn published_among(
        &self,
        actor: &Actor,
        candidates: &BTreeSet<CandidateDigest>,
    ) -> Result<Vec<CandidateDigest>, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        Ok(work.published_among(actor.project, candidates).await?)
    }

    /// Whether there are proposals, and which wait for the approval of `actor`. It reads nothing of what is
    /// proposed.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn glance(&self, actor: &Actor) -> Result<ProposalsGlance, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let open = work.open_proposals_in_brief(actor.project).await?;
        if open.is_empty() {
            return Ok(ProposalsGlance {
                has_any: work.has_proposals(actor.project).await?,
                waiting: Vec::new(),
            });
        }
        let people = People::load(&mut work, &self.hot_rules).await?;
        let viewer = people.asking(actor)?;
        let ends = work.last_ends(actor.project).await?;
        let open = open.into_iter();
        let waiting = open.filter(|one| waits(&people, &viewer, &ends, one));
        let waiting = waiting.map(|one| {
            Ok(WaitingProposal {
                by: people.handle(one.sought.by)?,
                id: one.id,
                candidate: one.candidate,
                recipient: one.recipient,
                at: one.sought.at,
            })
        });
        Ok(ProposalsGlance {
            has_any: true,
            waiting: waiting.collect::<Result<_, AppError>>()?,
        })
    }
}

/// Whether the proposal waits for the approval of `viewer`, with `ends` of the last publications at their
/// recipients.
fn waits(
    people: &People,
    viewer: &ActingMember<'_>,
    ends: &BTreeMap<RecipientName, OffsetDateTime>,
    one: &OpenProposal,
) -> bool {
    let last_end = ends.get(&one.recipient).copied();
    people.waits_for(viewer, &one.recipient, last_end, &one.sought)
}
