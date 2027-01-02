//! The proposals of the in-memory store.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{MemberId, ProjectId, ProposalId};
use yw_domain::proposal::{CandidateDigest, CandidateStart, Proposal, ProposalEnd, ProposalState};
use yw_domain::recipient::RecipientName;

use super::MemoryTx;
use crate::ports::{
    OpenProposal, ProposalRows, ProposalsListed, PublicationEnd, StoreError, StoreResult,
};

/// Each proposal, by its project and its number.
pub(super) type ProposalsState = BTreeMap<(ProjectId, ProposalId), Proposal>;

fn is_publishing(proposal: &Proposal) -> bool {
    matches!(proposal.state, ProposalState::Publishing { .. })
}

/// When the proposal closed in this way, if it did.
fn ended_at(proposal: &Proposal, end: PublicationEnd) -> Option<OffsetDateTime> {
    let closing = proposal.closing()?;
    let is_so = match end {
        PublicationEnd::Published => matches!(closing.end, ProposalEnd::Published { .. }),
        PublicationEnd::Failed => matches!(closing.end, ProposalEnd::Failed { .. }),
    };
    is_so.then_some(closing.at)
}

/// The members whom the proposal names.
pub(super) fn members_of(proposal: &Proposal) -> impl Iterator<Item = MemberId> {
    let approver = proposal.approval().map(|approval| approval.by);
    let closer = proposal.closing().map(|closing| closing.by);
    let leader = proposal.hand.as_ref().map(|held| held.by);
    let others = [approver, closer, leader].into_iter().flatten();
    std::iter::once(proposal.by).chain(others)
}

impl MemoryTx {
    fn proposals_of(&self, project: ProjectId) -> impl DoubleEndedIterator<Item = &Proposal> {
        let all = self.work.proposals.iter();
        all.filter(move |((of, _), _)| *of == project)
            .map(|(_, proposal)| proposal)
    }

    fn open_proposals<'a>(
        &'a self,
        project: ProjectId,
        is_meant: impl Fn(&Proposal) -> bool + 'a,
    ) -> impl Iterator<Item = &'a Proposal> {
        let all = self.proposals_of(project);
        all.filter(move |proposal| proposal.is_open() && is_meant(proposal))
    }

    /// Whether another stored proposal leaves this one no place.
    fn is_proposal_a_second(&self, project: ProjectId, proposal: &Proposal) -> bool {
        let mut others = self.open_proposals(project, |other| other.id != proposal.id);
        others.any(|other| {
            let is_same = other.proposed.candidate == proposal.proposed.candidate;
            let is_there = other.proposed.recipient == proposal.proposed.recipient;
            (proposal.is_open() && is_same)
                || (is_publishing(proposal) && is_publishing(other) && is_there)
        })
    }
}

#[async_trait]
impl ProposalRows for MemoryTx {
    async fn insert_proposal(
        &mut self,
        project: ProjectId,
        proposal: &Proposal,
    ) -> StoreResult<()> {
        let key = (project, proposal.id);
        let is_taken = self.work.proposals.contains_key(&key);
        if is_taken || self.is_proposal_a_second(project, proposal) {
            return Err(StoreError::Duplicate);
        }
        self.work.proposals.insert(key, proposal.clone());
        Ok(())
    }

    async fn update_proposal(
        &mut self,
        project: ProjectId,
        proposal: &Proposal,
    ) -> StoreResult<()> {
        if self.is_proposal_a_second(project, proposal) {
            return Err(StoreError::Duplicate);
        }
        if let Some(kept) = self.work.proposals.get_mut(&(project, proposal.id)) {
            kept.state = proposal.state.clone();
            kept.hand = proposal.hand.clone();
        }
        Ok(())
    }

    async fn proposal(
        &mut self,
        project: ProjectId,
        id: ProposalId,
    ) -> StoreResult<Option<Proposal>> {
        Ok(self.work.proposals.get(&(project, id)).cloned())
    }

    async fn open_proposal_of(
        &mut self,
        project: ProjectId,
        candidate: &CandidateDigest,
    ) -> StoreResult<Option<Proposal>> {
        let is_of = |proposal: &Proposal| proposal.proposed.candidate == *candidate;
        Ok(self.open_proposals(project, is_of).next().cloned())
    }

    async fn latest_proposal_of(
        &mut self,
        project: ProjectId,
        candidate: &CandidateDigest,
    ) -> StoreResult<Option<Proposal>> {
        let of = self.proposals_of(project);
        let of = of.filter(|proposal| proposal.proposed.candidate == *candidate);
        let latest = of.max_by_key(|proposal| (proposal.is_open(), proposal.id));
        Ok(latest.cloned())
    }

    async fn candidates_starting_with(
        &mut self,
        project: ProjectId,
        start: &CandidateStart,
        most: u32,
    ) -> StoreResult<Vec<CandidateDigest>> {
        let candidates = self
            .proposals_of(project)
            .map(|one| &one.proposed.candidate);
        let meant = candidates.filter(|one| one.as_str().starts_with(start.as_str()));
        let meant: BTreeSet<&CandidateDigest> = meant.collect();
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        Ok(meant.into_iter().take(most).cloned().collect())
    }

    async fn recipients_in_use(&mut self, project: ProjectId) -> StoreResult<Vec<RecipientName>> {
        let counts = |proposal: &&Proposal| {
            proposal.is_open()
                || ended_at(proposal, PublicationEnd::Published).is_some()
                || ended_at(proposal, PublicationEnd::Failed).is_some()
        };
        let counting = self.proposals_of(project).filter(counts);
        let recipients: BTreeSet<&RecipientName> = counting
            .map(|proposal| &proposal.proposed.recipient)
            .collect();
        Ok(recipients.into_iter().cloned().collect())
    }

    async fn open_proposals_to(
        &mut self,
        project: ProjectId,
        recipient: &RecipientName,
    ) -> StoreResult<Vec<Proposal>> {
        let is_to = |proposal: &Proposal| proposal.proposed.recipient == *recipient;
        Ok(self.open_proposals(project, is_to).cloned().collect())
    }

    async fn open_proposals_led_by(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<Proposal>> {
        let is_led = |proposal: &Proposal| {
            let hand = proposal.hand.as_ref();
            hand.is_some_and(|held| held.by == member)
        };
        Ok(self.open_proposals(project, is_led).cloned().collect())
    }

    async fn proposals(
        &mut self,
        project: ProjectId,
        listed: ProposalsListed,
        most: u32,
    ) -> StoreResult<Vec<Proposal>> {
        let newest = self.proposals_of(project).rev();
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        let mut meant: Vec<&Proposal> = match listed {
            ProposalsListed::Open => newest.filter(|one| one.is_open()).collect(),
            ProposalsListed::Closed => newest.filter(|one| !one.is_open()).collect(),
            ProposalsListed::All => newest.collect(),
        };
        if listed == ProposalsListed::Closed {
            meant.sort_by_key(|one| Reverse(one.closing().map(|closing| closing.at)));
        }
        Ok(meant.into_iter().take(most).cloned().collect())
    }

    async fn open_proposals_in_brief(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<OpenProposal>> {
        let open = self.open_proposals(project, |_| true);
        let brief = open.map(|one| OpenProposal {
            id: one.id,
            candidate: one.proposed.candidate.clone(),
            recipient: one.proposed.recipient.clone(),
            sought: one.approval_sought(),
        });
        Ok(brief.collect())
    }

    async fn has_proposals(&mut self, project: ProjectId) -> StoreResult<bool> {
        Ok(self.proposals_of(project).next().is_some())
    }

    async fn published_among(
        &mut self,
        project: ProjectId,
        candidates: &BTreeSet<CandidateDigest>,
    ) -> StoreResult<Vec<CandidateDigest>> {
        let published = self.proposals_of(project);
        let published = published.filter(|one| ended_at(one, PublicationEnd::Published).is_some());
        let published: BTreeSet<_> = published.map(|one| &one.proposed.candidate).collect();
        Ok(candidates
            .iter()
            .filter(|one| published.contains(one))
            .cloned()
            .collect())
    }

    async fn last_ended_at(
        &mut self,
        project: ProjectId,
        recipient: &RecipientName,
        end: PublicationEnd,
        before: Option<OffsetDateTime>,
    ) -> StoreResult<Option<Proposal>> {
        let to = self.proposals_of(project);
        let to = to.filter(|proposal| proposal.proposed.recipient == *recipient);
        let ended = to.filter_map(|proposal| ended_at(proposal, end).map(|at| (at, proposal)));
        let ended = ended.filter(|(at, _)| before.is_none_or(|before| *at < before));
        let last = ended.max_by_key(|(at, proposal)| (*at, proposal.id));
        Ok(last.map(|(_, proposal)| proposal.clone()))
    }

    async fn last_ends(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<BTreeMap<RecipientName, OffsetDateTime>> {
        let mut ends = BTreeMap::new();
        for proposal in self.proposals_of(project) {
            for end in [PublicationEnd::Published, PublicationEnd::Failed] {
                if let Some(at) = ended_at(proposal, end) {
                    let last = ends.entry(proposal.proposed.recipient.clone());
                    let last = last.or_insert(at);
                    *last = (*last).max(at);
                }
            }
        }
        Ok(ends)
    }

    async fn delete_old_proposals(
        &mut self,
        project: ProjectId,
        closed_before: OffsetDateTime,
    ) -> StoreResult<u64> {
        let mut last: BTreeSet<ProposalId> = BTreeSet::new();
        for end in [PublicationEnd::Published, PublicationEnd::Failed] {
            let mut there: BTreeMap<&RecipientName, (OffsetDateTime, ProposalId)> = BTreeMap::new();
            for proposal in self.proposals_of(project) {
                if let Some(at) = ended_at(proposal, end) {
                    let kept = there.entry(&proposal.proposed.recipient);
                    let kept = kept.or_insert((at, proposal.id));
                    *kept = (*kept).max((at, proposal.id));
                }
            }
            last.extend(there.into_values().map(|(_, id)| id));
        }
        let before = self.work.proposals.len();
        self.work.proposals.retain(|(of, id), proposal| {
            let is_old = proposal
                .closing()
                .is_some_and(|closing| closing.at < closed_before);
            *of != project || !is_old || last.contains(id)
        });
        let removed = before - self.work.proposals.len();
        Ok(u64::try_from(removed).unwrap_or(u64::MAX))
    }
}
