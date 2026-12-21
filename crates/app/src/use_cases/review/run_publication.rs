//! A local run records and settles one pull request of one original claim.

use time::OffsetDateTime;
use yw_domain::claim::{Claim, ClaimInstance};
use yw_domain::event::EventKind;
use yw_domain::ids::ItemId;
use yw_domain::item::{Evidence, ItemStatus};
use yw_domain::radar::BranchName;
use yw_domain::review::{PrEnd, PrRef, PrSettled, decide_pr_end, merge_counts};

use super::{Departure, ReportPr, StartReview, StartReviewInput};
use crate::actor::Actor;
use crate::error::AppError;
use crate::use_cases::common::existing_item;
use crate::use_cases::give_evidence::take_run_checks;
use crate::use_cases::grant_endings::end_orphaned_grants;
use crate::use_cases::handover::Handovers;
use crate::use_cases::radar::{MergedInto, Radar};
use crate::use_cases::wide_asks::Announcer;
use crate::work::Work;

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
        /// When the forge observed the merge, if the caller reported a timestamp.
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
    /// Records a run's pull request on the claim it started with, retaining the review's current
    /// continuation policy. An authoritative end already recorded on that claim also acknowledges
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
        let history = history(&mut work, expected, &input.review.pr).await?;
        if history.ended() {
            return Ok(());
        }
        if history == Association::Dropped {
            return Err(AppError::RunReviewChanged);
        }
        let current = work.claim(actor.project, input.review.item).await?;
        let claim = original_claim(&current, expected)?;
        if claim.state.records(&input.review.pr) {
            return Ok(());
        }
        let settings = work.project_settings(&self.hot_rules).await?;
        self.record(
            &mut work,
            actor,
            StartReviewInput {
                item: input.review.item,
                pr: input.review.pr,
                more: claim.state.review().is_some_and(|review| review.more()),
                head: Some(input.head),
            },
            now,
            &settings,
        )
        .await?;
        work.commit(&*self.notifier).await
    }
}

impl ReportPr {
    /// Applies a run's verified PR end to exactly the original claim, using the project's
    /// delivery policy. An earlier authoritative end is reconciled in the same transaction.
    ///
    /// # Errors
    /// A refusal if the original claim or its association cannot be verified.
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
                let radar = Radar {
                    ids: &*self.ids,
                    schemes: &self.ref_schemes,
                    settings: &settings,
                    now,
                };
                let merged_branch = if end.delivers()
                    && let VerifiedEnd::Merged {
                        base, merged_at, ..
                    } = &input.end
                {
                    let authors: Vec<_> = work
                        .claims(actor.project)
                        .await?
                        .into_iter()
                        .filter(|claim| claim.state.records(pr))
                        .collect();
                    let ends = authors
                        .iter()
                        .filter_map(|claim| decide_pr_end(claim, pr, end, now))
                        .filter(|left| matches!(left, PrSettled::Completed { .. }))
                        .map(|left| left.claim().item)
                        .collect();
                    radar
                        .merged(
                            &mut work,
                            &MergedInto {
                                pr,
                                base: base.as_str(),
                                merged_at: merged_at.unwrap_or(now),
                                files: None,
                                head: None,
                                authors: &authors,
                                ends: &ends,
                            },
                        )
                        .await?
                } else {
                    None
                };
                let handovers = Handovers {
                    ids: &*self.ids,
                    schemes: &self.ref_schemes,
                    settings: &settings,
                    now,
                };
                if matches!(settled, PrSettled::Completed { .. })
                    && let Some(evidence) = evidence
                {
                    take_run_checks(&mut work, item.id, evidence, actor.member, now).await?;
                }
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
                let completed = matches!(settled, PrSettled::Completed { .. });
                if !completed
                    && let Some(branch) = merged_branch
                    && branch.items.contains(&item.id)
                {
                    radar
                        .drop_footprint(&mut work, item.id, &branch.repo)
                        .await?;
                }
                work.commit(&*self.notifier).await?;
                return Ok(completed);
            }
            _ => return Err(AppError::RunReviewChanged),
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
            let origin = match &event.kind {
                EventKind::Claimed(claim) => Some(claim.member),
                EventKind::TakenOver(claim) => Some(claim.member),
                _ => None,
            };
            if let Some(member) = origin {
                let expected_origin = member == expected.member && event.at == expected.claimed_at;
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
                _ => {}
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
