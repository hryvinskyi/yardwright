//! A local run records and settles one pull request of one original claim.

use time::OffsetDateTime;
use yw_domain::claim::{Claim, ClaimInstance};
use yw_domain::event::EventKind;
use yw_domain::ids::ItemId;
use yw_domain::item::{Evidence, ItemStatus};
use yw_domain::radar::BranchName;
use yw_domain::review::{PrEnd, PrRef, PrSettled, ReviewRequest, decide_pr_end, merge_counts};

use super::{Departure, ReportPr, StartReview};
use crate::actor::Actor;
use crate::error::AppError;
use crate::use_cases::give_evidence::take_run_checks;
use crate::use_cases::grant_endings::end_orphaned_grants;
use crate::use_cases::handover::Handovers;
use crate::use_cases::lookups::existing_item;
use crate::use_cases::release::opened_claim;
use crate::use_cases::what_follows::nobody_says;
use crate::use_cases::wide_asks::Announcer;
use crate::work::Work;

#[cfg(test)]
mod tests;

/// The immutable claim and pull request associated with a local run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunReview {
    /// The work item.
    pub item: ItemId,
    /// The start time of this claim, which renewals preserve.
    pub claimed_at: OffsetDateTime,
    /// The exact pull request.
    pub pr: PrRef,
}

impl RunReview {
    fn instance(&self, actor: &Actor) -> ClaimInstance {
        ClaimInstance {
            item: self.item,
            member: actor.member,
            claimed_at: self.claimed_at,
        }
    }
}

/// Records a pull request on the original claim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordRunReview {
    /// The claim and pull request.
    pub review: RunReview,
    /// The expected managed owner, or none for an ordinary claim.
    pub run: Option<String>,
    /// The head branch verified by the run.
    pub head: BranchName,
}

/// What a run observed about its checked pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifiedEnd {
    /// The pull request merged into the observed base, with automated check evidence.
    Merged {
        /// The branch the pull request merged into.
        base: BranchName,
        /// When the run observed the merge. Radar uses the authoritative report's timestamp.
        merged_at: Option<OffsetDateTime>,
        /// The evidence from the checked run.
        evidence: Evidence,
    },
    /// The pull request closed without a merge.
    Closed,
}

/// Settles the original claim's association with the observed pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettleRunReview {
    /// The claim and pull request.
    pub review: RunReview,
    /// The observed end.
    pub end: VerifiedEnd,
}

impl StartReview {
    /// Records a run's pull request on the claim it started with. What the holder said of whether more
    /// follow stands, and the run says nothing of it. An authoritative end recorded on it acknowledges
    /// the handoff.
    ///
    /// # Errors
    /// A refusal if the original claim or its association cannot be verified.
    pub async fn execute_run(&self, actor: &Actor, input: RecordRunReview) -> Result<(), AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        existing_item(&mut work, input.review.item).await?;
        let expected = input.review.instance(actor);
        let current = work.claim(actor.project, input.review.item).await?;
        let history = history(&mut work, expected, &input.review.pr).await?;
        if history.ended() {
            return Ok(());
        }
        if history == Association::Dropped {
            return Err(AppError::RunReviewChanged);
        }
        let claim = original_claim(&current, expected)?;
        if claim.run != input.run {
            return Err(AppError::RunReviewChanged);
        }
        let settings = work.project_settings(&self.hot_rules).await?;
        let more = nobody_says(&mut work, claim).await?;
        self.record(
            &mut work,
            ReviewRequest {
                item: input.review.item,
                by: actor.member,
                pr: input.review.pr,
                more,
            },
            Some(input.head),
            now,
            &settings,
        )
        .await?;
        work.commit(&*self.notifier).await
    }
}

impl ReportPr {
    /// Applies a run's PR end to exactly the original claim. A delivering merge must already
    /// have been applied by the tracker or an authorized import.
    ///
    /// # Errors
    /// A refusal if the original claim or its association cannot be verified, or if a
    /// delivering merge is awaiting the project's report.
    pub async fn execute_run(
        &self,
        actor: &Actor,
        input: SettleRunReview,
    ) -> Result<bool, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let item = existing_item(&mut work, input.review.item).await?;
        let settings = work.project_settings(&self.hot_rules).await?;
        let pr = &input.review.pr;
        if settings.repo_of_pr(pr).is_none() {
            return Err(AppError::RunReviewChanged);
        }
        let expected = input.review.instance(actor);
        let current = work.claim(actor.project, item.id).await?;
        let history = history(&mut work, expected, pr).await?;
        let (end, base, evidence) = match &input.end {
            VerifiedEnd::Merged { base, evidence, .. } => {
                let end = if merge_counts(&settings, pr, base.as_str()) {
                    PrEnd::Merged
                } else {
                    PrEnd::MergedElsewhere
                };
                (end, Some(base.as_str()), Some(evidence))
            }
            VerifiedEnd::Closed => (PrEnd::Closed, None, None),
        };
        let completed = match history {
            Association::Merged { completed } if base.is_some() => {
                completed && current.is_none() && item.status == ItemStatus::Done
            }
            Association::Closed if end == PrEnd::Closed => false,
            Association::Recorded => {
                let claim = original_claim(&current, expected)?;
                let settled =
                    decide_pr_end(claim, pr, end, now).ok_or(AppError::RunReviewChanged)?;
                if end.delivers() {
                    return Err(AppError::RunMergePending);
                }
                let handovers = Handovers {
                    ids: &*self.ids,
                    schemes: &self.ref_schemes,
                    settings: &settings,
                    now,
                };
                Departure {
                    pr,
                    merged_base: base,
                    end,
                    handovers: &handovers,
                }
                .settle(&mut work, &settled)
                .await?;
                end_orphaned_grants(&mut work, now).await?;
                if matches!(settled, PrSettled::Working { .. }) {
                    Announcer {
                        ids: &*self.ids,
                        schemes: &self.ref_schemes,
                        settings: &settings,
                        now,
                    }
                    .announce_due(&mut work)
                    .await?;
                }
                handovers.settle(&mut work).await?;
                work.commit(&*self.notifier).await?;
                return Ok(false);
            }
            Association::Unrecorded
            | Association::Dropped
            | Association::Merged { .. }
            | Association::Closed => return Err(AppError::RunReviewChanged),
        };
        if completed && let Some(evidence) = evidence {
            take_run_checks(&mut work, item.id, evidence, actor.member, now).await?;
        }
        work.commit(&*self.notifier).await?;
        Ok(completed)
    }
}

fn original_claim(current: &Option<Claim>, expected: ClaimInstance) -> Result<&Claim, AppError> {
    current
        .as_ref()
        .filter(|claim| claim.instance() == expected)
        .ok_or(AppError::RunReviewChanged)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Association {
    #[default]
    Unrecorded,
    Recorded,
    Dropped,
    Merged {
        completed: bool,
    },
    Closed,
}

impl Association {
    const fn ended(self) -> bool {
        matches!(self, Self::Merged { .. } | Self::Closed)
    }
}

/// Reads only the most recent claim's history. A completion belongs to the nearest preceding PR
/// end by that holder. A drop is distinct from a reported end.
async fn history(
    work: &mut Work,
    expected: ClaimInstance,
    pr: &PrRef,
) -> Result<Association, AppError> {
    const PAGE: usize = 100;
    let project = work.project_id();
    let mut trace = Association::Unrecorded;
    let mut completed = false;
    let mut origin_seen = false;
    let mut before = None;
    loop {
        let events = work
            .item_events(project, expected.item, before, PAGE)
            .await?;
        for event in &events {
            if origin_seen && event.at < expected.claimed_at {
                return Ok(trace);
            }
            let origin = if let EventKind::Claimed(claim) = &event.kind {
                Some(claim.member)
            } else if let EventKind::TakenOver(claim) = &event.kind {
                Some(claim.member)
            } else {
                None
            };
            if let Some(member) = origin {
                let expected_origin =
                    member == expected.member && opened_claim(event.at, expected.claimed_at);
                if origin_seen == expected_origin {
                    return Err(AppError::RunReviewChanged);
                }
                origin_seen = true;
                continue;
            }
            if origin_seen || trace != Association::Unrecorded {
                continue;
            }
            match &event.kind {
                EventKind::CompletedByMerge(done) if done.member == expected.member => {
                    completed = true
                }
                EventKind::PrMerged(report) if report.member == expected.member => {
                    if report.pr == *pr {
                        trace = Association::Merged { completed };
                    }
                    completed = false;
                }
                EventKind::PrClosed(report)
                    if report.member == expected.member && report.pr == *pr =>
                {
                    trace = Association::Closed;
                }
                EventKind::PrDropped(report)
                    if report.member == expected.member && report.pr == *pr =>
                {
                    trace = Association::Dropped;
                }
                EventKind::ReviewStarted(review)
                    if review.member == expected.member && review.prs.contains(pr) =>
                {
                    trace = Association::Recorded;
                }
                EventKind::ItemCreated(_)
                | EventKind::Claimed(_)
                | EventKind::Renewed(_)
                | EventKind::TakenOver(_)
                | EventKind::Released(_)
                | EventKind::Completed(_)
                | EventKind::ItemReopened(_)
                | EventKind::ForceReleased(_)
                | EventKind::ReleasedStale(_)
                | EventKind::AreasReturned(_)
                | EventKind::AreasHandedOn(_)
                | EventKind::Reserved(_)
                | EventKind::Granted(_)
                | EventKind::GrantRevoked(_)
                | EventKind::ThreadStarted(_)
                | EventKind::MessagePosted(_)
                | EventKind::SettingsChanged(_)
                | EventKind::ItemUpdated(_)
                | EventKind::DependencyAdded(_)
                | EventKind::DependencyRemoved(_)
                | EventKind::Acked(_)
                | EventKind::WideClaimed(_)
                | EventKind::WideGrantedByAck(_)
                | EventKind::SlotTaken(_)
                | EventKind::SlotRenewed(_)
                | EventKind::SlotQueued(_)
                | EventKind::SlotLeft(_)
                | EventKind::SlotOffered(_)
                | EventKind::SlotOfferLapsed(_)
                | EventKind::SlotReleased(_)
                | EventKind::SlotExpired(_)
                | EventKind::SlotForceReleased(_)
                | EventKind::SlotStalled(_)
                | EventKind::SlotResumed(_)
                | EventKind::SlotStallTakenOver(_)
                | EventKind::Escalated(_)
                | EventKind::MemberRemoved(_)
                | EventKind::ProjectChanged(_)
                | EventKind::MemberRoleChanged(_)
                | EventKind::MemberJoined(_)
                | EventKind::InvitationMade(_)
                | EventKind::InvitationWithdrawn(_)
                | EventKind::ProjectEnding(_)
                | EventKind::ProjectKept(_)
                | EventKind::Pruned(_)
                | EventKind::ThreadDeleted(_)
                | EventKind::ReviewStarted(_)
                | EventKind::PrMerged(_)
                | EventKind::PrClosed(_)
                | EventKind::PrDropped(_)
                | EventKind::ReviewEnded(_)
                | EventKind::CompletedByMerge(_)
                | EventKind::CompletedByClose(_)
                | EventKind::BranchRecorded(_)
                | EventKind::FootprintChanged(_)
                | EventKind::OverlapFound(_)
                | EventKind::OverlapOrdered(_)
                | EventKind::YieldRequested(_)
                | EventKind::AreaHandedOver(_)
                | EventKind::ClaimNarrowed(_)
                | EventKind::ClaimPassed(_)
                | EventKind::WaitWithdrawn(_)
                | EventKind::YieldUnescalated(_)
                | EventKind::HookReported(_)
                | EventKind::FeedbackGiven(_)
                | EventKind::PrStateReported(_)
                | EventKind::PrHeadChanged(_)
                | EventKind::WorktreeTaken(_)
                | EventKind::WorktreeReleased(_)
                | EventKind::RunMoved(_)
                | EventKind::CandidateMoved(_)
                | EventKind::DocumentChanged(_)
                | EventKind::ItemChanged(_)
                | EventKind::ItemMoved(_)
                | EventKind::HoldSet(_)
                | EventKind::HoldLifted(_)
                | EventKind::NoteAdded(_)
                | EventKind::NoteChanged(_)
                | EventKind::NoteRemoved(_)
                | EventKind::NoteReacted(_)
                | EventKind::FileAttached(_)
                | EventKind::FileRemoved(_)
                | EventKind::Linked(_)
                | EventKind::Unlinked(_)
                | EventKind::ItemDropped(_)
                | EventKind::StageChanged(_)
                | EventKind::EvidenceGiven(_)
                | EventKind::QaTold(_)
                | EventKind::ItemPublished(_)
                | EventKind::LabelChanged(_) => {}
            }
        }
        if events.len() < PAGE {
            return if origin_seen {
                Ok(trace)
            } else {
                Err(AppError::RunReviewChanged)
            };
        }
        before = events.last().map(|event| event.id);
    }
}
