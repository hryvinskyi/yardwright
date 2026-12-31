//! What the pages show of the proposals: all of them in order, and whether some wait for whoever looks.

use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::ids::ProposalId;
use yw_domain::proposal::CandidateDigest;
use yw_domain::recipient::RecipientName;

use super::people::People;
use super::{MOST_PROPOSALS_LISTED, NamedProposal, Proposals};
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
        let open = work
            .proposals(actor.project, ProposalsListed::Open, MOST_PROPOSALS_LISTED)
            .await?;
        let open = open.into_iter().map(|proposal| {
            let sought = proposal.approval_sought();
            let recipient = &proposal.proposed.recipient;
            Ok(OverviewedProposal {
                is_approval_standing: people.is_approval_standing(recipient, &sought),
                waits_for_viewer: people.waits_for(&viewer, recipient, &sought),
                named: people.named(proposal)?,
            })
        });
        let mut open = open.collect::<Result<Vec<_>, AppError>>()?;
        open.sort_by_key(|one| !one.waits_for_viewer);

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
            closed: closed.collect::<Result<_, _>>()?,
            has_more_closed,
        })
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
        let waits = |one: &OpenProposal| people.waits_for(&viewer, &one.recipient, &one.sought);
        let waiting = open.into_iter().filter(waits).map(|one| {
            Ok(WaitingProposal {
                by: people.handle(one.sought.by)?,
                id: one.id,
                candidate: one.candidate,
                recipient: one.recipient,
                at: one.at,
            })
        });
        Ok(ProposalsGlance {
            has_any: true,
            waiting: waiting.collect::<Result<_, AppError>>()?,
        })
    }
}
