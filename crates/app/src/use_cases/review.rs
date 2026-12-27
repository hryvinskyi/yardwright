//! Review: a holder records the pull requests of their claim, an integration reports what became of
//! them, and reads which claims wait in review and what status their pull requests get.

use std::collections::BTreeSet;
use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::claim::Claim;
use yw_domain::event::{self, EventKind, PrMerged, PrReported};
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::ItemId;
use yw_domain::item::ItemStatus;
use yw_domain::paths::RelPath;
use yw_domain::pr_status::{PrState, StatusContext, pr_status};
use yw_domain::radar::{BranchName, BranchSource, learned_head};
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_domain::review::{
    DropRequest, PrEnd, PrRef, PrSettled, ReviewRequest, Says, decide_drop_pr, decide_pr_end,
    decide_review, merge_counts,
};
use yw_domain::settings::ProjectSettings;
use yw_domain::tracker::{IssueNumber, TrackerRepo};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing};
use crate::named::{ItemName, NamedClaim, Names, refuse};
use crate::ports::{Clock, EventNotifier, ForgePull, IdGen, Store};
use crate::use_cases::claim_ending::{Ending, close_claim, tell_holder};
use crate::use_cases::common::existing_item;
use crate::use_cases::grant_endings::end_orphaned_grants;
use crate::use_cases::handover::Handovers;
use crate::use_cases::radar::{MergedInto, Radar};
use crate::use_cases::report_pr_state::ConflictNotice;
use crate::use_cases::slots::Scene;
use crate::use_cases::tracker_forge::outside_forge_refused;
use crate::use_cases::what_follows::reckoned_now;
use crate::use_cases::wide_asks::Announcer;
use crate::work::Work;

mod run_publication;
pub use run_publication::{RecordRunReview, RunReview, SettleRunReview, VerifiedEnd};

/// What a holder asks: record this pull request on their claim of `item`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartReviewInput {
    /// The item, by local id.
    pub item: ItemId,
    /// The pull request.
    pub pr: PrRef,
    /// Whether more pull requests of the item follow this one.
    pub more: bool,
    /// The pull request's head branch, when the holder names it; without it, the head yw knows is
    /// used, if any.
    pub head: Option<BranchName>,
}

/// A claim in review, with its item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewedClaim {
    /// The claim and its holder's handle.
    pub claim: NamedClaim,
    /// The item.
    pub item: ItemName,
}

/// Records a pull request on the caller's claim: the claim is in review and no longer goes stale
/// while the pull request is open. It keeps its areas unless the item's tracker moves it into a
/// state that hands its work on, or the sweep gives back an area its work left idle. A request to hand one of its areas over
/// asked before is no longer counted, in the same transaction, so that it is asked again once the
/// claim is worked on again. A pull request that delivers several items is recorded on each of the
/// caller's claims, one call for each.
///
/// A head branch named with the pull request is recorded as the claim's branch in the pull
/// request's repository, learned from that pull request: it replaces any branch learned another
/// way, and a head of the same pull request, but not another pull request's head while the claim
/// still records the pull request whose head it holds. A pull request recorded with no head named
/// takes the head this claim learned from it already, or else the one another claim that records
/// it learned, or else the one the project's tracker was last read with, while it read the pull
/// request as open, under the same rules. A change of branch appends `BranchRecorded` and drops the
/// claim's footprint of that repository.
///
/// A pull request new to the claim that an integration last reported as not merging cleanly into
/// its base is told to the holder at once, in the claim's conversation, as a report of that
/// conflict tells the holder of every claim that records the pull request; not once the project's
/// tracker was read with the pull request ended.
pub struct StartReview {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
    ref_schemes: Arc<RefSchemeRegistry>,
}

impl StartReview {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
            ref_schemes: deps.ref_schemes.clone(),
        }
    }

    /// Records the pull request; recording one the claim has changes at most whether more follow
    /// and, when a head is named or yw knows one now, the claim's branch.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item;
    /// [`AppError::Review`] when nobody or another member holds it, the claim is stale, another
    /// member's claim recorded the pull request (naming its holder and item), or no listed
    /// repository has it; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: StartReviewInput,
    ) -> Result<ReviewedClaim, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let settings = work.project_settings(&self.hot_rules).await?;
        let request = ReviewRequest {
            item: input.item,
            by: actor.member,
            pr: input.pr,
            more: Says::Holder(input.more),
        };
        let reviewed = self
            .record(&mut work, request, input.head, now, &settings)
            .await?;
        work.commit(&*self.notifier).await?;
        Ok(reviewed)
    }

    /// Records the pull request in the unit `work`, as the holder that `request` names would, from
    /// the branch `head` when that is known.
    ///
    /// # Errors
    /// As [`Self::execute`].
    pub(crate) async fn record(
        &self,
        work: &mut Work,
        request: ReviewRequest,
        head: Option<BranchName>,
        now: OffsetDateTime,
        settings: &ProjectSettings,
    ) -> Result<ReviewedClaim, AppError> {
        let project = work.project_id();
        let item = existing_item(work, request.item).await?;
        let current = work.claim(project, item.id).await?;
        let claims = work.claims(project).await?;
        let started = match decide_review(current.as_ref(), &claims, &request, now, settings) {
            Ok(started) => started,
            Err(reason) => return Err(refuse(work, reason).await),
        };
        work.save_claim(project, &started.claim).await?;
        if started.added {
            let prs = started
                .claim
                .state
                .review()
                .map(|review| review.prs().clone())
                .unwrap_or_default();
            work.record(
                now,
                EventKind::ReviewStarted(event::ReviewStarted {
                    item: item.id,
                    member: request.by,
                    prs,
                }),
            )
            .await?;
        }
        let repo = settings.repo_of_pr(&request.pr);
        let known = head.or_else(|| {
            learned_head(current.iter().chain(&claims), &repo?.id, &request.pr).cloned()
        });
        let seen = pull_seen(work, &request.pr).await?;
        let ended = seen.as_ref().is_some_and(|pull| pull.end.is_some());
        let head = known.or_else(|| seen.filter(|_| !ended).and_then(|pull| pull.own_branch()));
        let claim = match (head, repo) {
            (Some(head), Some(repo)) => {
                Radar {
                    ids: &*self.ids,
                    schemes: &self.ref_schemes,
                    settings,
                    now,
                }
                .record_branch(
                    work,
                    &started.claim,
                    &repo.id,
                    &head,
                    BranchSource::PullRequest(request.pr.clone()),
                )
                .await?
            }
            _ => started.claim.clone(),
        };
        if started.added && !ended && work.pr_mergeable(project, &request.pr).await? == Some(false)
        {
            ConflictNotice {
                ids: &*self.ids,
                schemes: &self.ref_schemes,
                now,
            }
            .tell(work, &started.claim, &request.pr, repo)
            .await?;
        }
        Handovers {
            ids: &*self.ids,
            schemes: &self.ref_schemes,
            settings,
            now,
        }
        .settle(work)
        .await?;
        Ok(ReviewedClaim {
            claim: Names::load(work).await?.claim(claim)?,
            item: ItemName::of(&item, &self.ref_schemes),
        })
    }
}

/// `pr` as the project's tracker was last read with it; `None` for one it never was.
async fn pull_seen(work: &mut Work, pr: &PrRef) -> Result<Option<ForgePull>, AppError> {
    let (Ok(repo), Ok(number)) = (
        TrackerRepo::parse(pr.repo_path()),
        IssueNumber::new(pr.number()),
    ) else {
        return Ok(None);
    };
    let project = work.project_id();
    let seen = work.forge_pull(project, &repo, number).await?;
    Ok(seen.map(|seen| seen.pull))
}

/// How an integration says a pull request ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReportedEnd {
    /// It was merged into the branch `base` (`main` or `refs/heads/main`).
    Merged {
        /// The branch it was merged into.
        base: String,
        /// When it was merged.
        merged_at: OffsetDateTime,
        /// The paths it changed, when the integration read them.
        files: Option<BTreeSet<RelPath>>,
        /// The branch it was merged from, when the integration read it.
        head: Option<BranchName>,
    },
    /// It was closed without being merged.
    Closed,
}

/// What an integration reports about a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrReport {
    /// The pull request.
    pub pr: PrRef,
    /// How it ended.
    pub end: ReportedEnd,
}

/// What a report did to one claim that recorded the pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettledClaim {
    /// The claim's item.
    pub item: ItemId,
    /// Where the claim stands now.
    pub became: AfterPr,
}

/// Where a claim stands once a pull request it recorded was merged or closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterPr {
    /// The pull request left the claim, which waits for its other pull requests.
    StillInReview,
    /// It left the claim without delivering its work; the claim waits for its other pull requests,
    /// whose merges no longer complete it, and its holder was told.
    SetAside,
    /// It left the claim, whose holder works on it again.
    Working,
    /// Its merge completed the claim; the item is done.
    Completed,
}

/// Applies an integration's report that a pull request was merged or closed, matched only against
/// the pull requests claims in review recorded. The report settles every claim that recorded the
/// pull request, in the order of their items and each by its own review: one can be completed while
/// another is worked on again, and the holder is told in each claim's own conversation. A report
/// nobody's claim matches changes no claim, so an integration may send every report again safely. A
/// merge into a branch that delivers the work also moves the base under every live branch measured
/// against that branch from an older base that changes a path it changed — other branches of the
/// claims that recorded it and go on included — each such moved base announced once, whether or not
/// a claim recorded the pull request. A claim the merge completes is told of its end alone, never
/// of a moved base. The merged branch is the one the report names, or else the one a claim that
/// recorded the pull request learned from it; while neither is known, the branch of each claim that
/// recorded it stands for it, except one learned from another pull request the claim still records.
/// A claim that goes on loses its footprint of the merged branch, whose work is in the base.
///
/// What was reported until then of whether the pull request merges cleanly is forgotten with every
/// end, recorded by a claim or not, so a claim that records it later is not told of that conflict.
/// Once every claim is settled, and in the same transaction, the areas other claims wait for
/// are handed over from the debt claims the report completed, and asked of those worked on again;
/// so nobody is asked or told about a claim the same report ends.
pub struct ReportPr {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
    ref_schemes: Arc<RefSchemeRegistry>,
}

impl ReportPr {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
            ref_schemes: deps.ref_schemes.clone(),
        }
    }

    /// Applies the report; answers the claims it settled, in the order of their items, none when no
    /// claim in review recorded the pull request: nobody did, or the report was applied before.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for a member who is neither an integration nor an admin;
    /// [`TrackerRefused::OwnsForge`] while the project's tracker reads its pull requests itself;
    /// [`AppError::Store`] when the store fails.
    ///
    /// [`TrackerRefused::OwnsForge`]: crate::error::TrackerRefused::OwnsForge
    pub async fn execute(
        &self,
        actor: &Actor,
        report: PrReport,
    ) -> Result<Vec<SettledClaim>, AppError> {
        actor.require_import()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let settings = work.project_settings(&self.hot_rules).await?;
        outside_forge_refused(&settings)?;
        let settled = self.apply(&mut work, &settings, report).await?;
        work.commit(&*self.notifier).await?;
        Ok(settled)
    }

    /// Applies the report in `work`, over a project whose settings are `settings`, leaving the
    /// commit to the caller; answers as [`ReportPr::execute`] does.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub(crate) async fn apply(
        &self,
        work: &mut Work,
        settings: &ProjectSettings,
        report: PrReport,
    ) -> Result<Vec<SettledClaim>, AppError> {
        let now = self.clock.now();
        let project = work.project_id();
        let end = match &report.end {
            ReportedEnd::Merged { base, .. } if merge_counts(settings, &report.pr, base) => {
                PrEnd::Merged
            }
            ReportedEnd::Merged { .. } => PrEnd::MergedElsewhere,
            ReportedEnd::Closed => PrEnd::Closed,
        };
        work.forget_pr_mergeable(project, &report.pr).await?;
        let recorded: Vec<Claim> = work
            .claims(project)
            .await?
            .into_iter()
            .filter(|claim| claim.state.records(&report.pr))
            .collect();
        let radar = Radar {
            ids: &*self.ids,
            schemes: &self.ref_schemes,
            settings,
            now,
        };
        let mut merged_branch = None;
        if let ReportedEnd::Merged {
            base,
            merged_at,
            files,
            head,
        } = &report.end
            && end.delivers()
        {
            let ends = recorded
                .iter()
                .filter_map(|claim| decide_pr_end(claim, &report.pr, end, now))
                .filter(|left| matches!(left, PrSettled::Completed { .. }))
                .map(|left| left.claim().item)
                .collect();
            let merge = MergedInto {
                pr: &report.pr,
                base,
                merged_at: *merged_at,
                files: files.as_ref(),
                head: head.as_ref(),
                authors: &recorded,
                ends: &ends,
            };
            merged_branch = radar.merged(work, &merge).await?;
        }
        if recorded.is_empty() {
            return Ok(Vec::new());
        }
        let handovers = Handovers {
            ids: &*self.ids,
            schemes: &self.ref_schemes,
            settings,
            now,
        };
        let departure = Departure {
            pr: &report.pr,
            merged_base: match &report.end {
                ReportedEnd::Merged { base, .. } => Some(base),
                ReportedEnd::Closed => None,
            },
            end,
            handovers: &handovers,
        };
        let mut settled = Vec::with_capacity(recorded.len());
        for recording in &recorded {
            // Settling a claim can change the ones after it, so each is read again as it stands.
            let Some(claim) = work.claim(project, recording.item).await? else {
                continue;
            };
            if let Some(left) = decide_pr_end(&claim, &report.pr, end, now) {
                settled.push(departure.settle(work, &left).await?);
            }
        }
        end_orphaned_grants(work, now).await?;
        if settled.iter().any(|claim| claim.became == AfterPr::Working) {
            Announcer {
                ids: &*self.ids,
                schemes: &self.ref_schemes,
                settings,
                now,
            }
            .announce_due(work)
            .await?;
        }
        handovers.settle(work).await?;
        if let Some(branch) = merged_branch {
            for claim in &settled {
                if claim.became != AfterPr::Completed && branch.items.contains(&claim.item) {
                    radar.drop_footprint(work, claim.item, &branch.repo).await?;
                }
            }
        }
        Ok(settled)
    }
}

/// A reported pull request as it leaves each claim that recorded it.
struct Departure<'a> {
    pr: &'a PrRef,
    merged_base: Option<&'a str>,
    end: PrEnd,
    handovers: &'a Handovers<'a>,
}

impl Departure<'_> {
    /// Settles one claim as `settled` decided: records that the pull request left it, stores the
    /// claim or closes it, records what became of it, and tells its holder unless the claim only
    /// waits for its other pull requests or goes on after a merge that delivered. What the change
    /// brings other claims — grants ended, areas handed over or asked for, wide claims announced —
    /// is left to the caller, once every claim is settled.
    async fn settle(&self, work: &mut Work, settled: &PrSettled) -> Result<SettledClaim, AppError> {
        let project = work.project_id();
        let now = self.handovers.now;
        let claim = settled.claim();
        let (item, member) = (claim.item, claim.member);
        let pr = self.pr.clone();
        let left = match self.end {
            PrEnd::Merged | PrEnd::MergedElsewhere => EventKind::PrMerged(PrMerged {
                item,
                member,
                pr,
                delivered: Some(self.end.delivers()),
            }),
            PrEnd::Closed => EventKind::PrClosed(PrReported { item, member, pr }),
        };
        work.record(now, left).await?;
        let became = match settled {
            PrSettled::StillInReview { .. } => {
                work.save_claim(project, claim).await?;
                AfterPr::StillInReview
            }
            PrSettled::SetAside { .. } => {
                work.save_claim(project, claim).await?;
                self.tell(work, claim, "Set aside in review", |item, title| {
                    self.set_aside(claim, item, title)
                })
                .await?;
                AfterPr::SetAside
            }
            PrSettled::Working { .. } => {
                work.save_claim(project, claim).await?;
                let ended = event::ReviewEnded {
                    item,
                    member,
                    by: None,
                };
                work.record(now, EventKind::ReviewEnded(ended)).await?;
                if !self.end.delivers() {
                    self.tell(work, claim, "Back from review", |item, title| {
                        self.back_from_review(item, title)
                    })
                    .await?;
                }
                AfterPr::Working
            }
            PrSettled::Completed { .. } => {
                let ending = Ending {
                    status: ItemStatus::Done,
                    event: EventKind::CompletedByMerge(event::CompletedByMerge { item, member }),
                };
                close_claim(work, claim, ending, self.handovers).await?;
                self.tell(work, claim, "Done by merge", |item, title| {
                    self.done_by_merge(item, title)
                })
                .await?;
                AfterPr::Completed
            }
        };
        Ok(SettledClaim { item, became })
    }

    async fn tell(
        &self,
        work: &mut Work,
        claim: &Claim,
        opening: &str,
        text: impl FnOnce(&str, &str) -> String,
    ) -> Result<(), AppError> {
        let Handovers {
            ids, schemes, now, ..
        } = *self.handovers;
        tell_holder(work, ids, schemes, claim, opening, text, now).await
    }

    /// How the pull request ended without delivering the work.
    fn undelivered(&self) -> String {
        match self.merged_base {
            Some(base) => format!(
                "was merged into {base}, which is not a branch the project protects, so its work is not delivered yet"
            ),
            None => "was closed without being merged".to_owned(),
        }
    }

    fn set_aside(&self, claim: &Claim, item: &str, title: &str) -> String {
        let waiting = claim
            .state
            .review()
            .map(|review| {
                review
                    .prs()
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        format!(
            "pull request {pr} {how}. Your claim on work item {item} \"{title}\" stays in review on {waiting}, but their merges no longer complete it: record the pull request that brings this work in (yw claim review {item} --pr <owner>/<repo>#<number>), or mark the item done yourself once it is in.",
            pr = self.pr,
            how = self.undelivered(),
        )
    }

    fn back_from_review(&self, item: &str, title: &str) -> String {
        format!(
            "pull request {pr} {how}, so your claim on work item {item} \"{title}\" is no longer in review. You still hold it and its areas; work on it again, record the pull request that brings the work in, or release it.",
            pr = self.pr,
            how = self.undelivered(),
        )
    }

    /// Says nothing of the areas being free: another claim of the same holder may hold them too.
    fn done_by_merge(&self, item: &str, title: &str) -> String {
        format!(
            "pull request {pr} merged; the claim on work item {item} \"{title}\" is done. It holds no areas any more and the item is done.",
            pr = self.pr,
        )
    }
}

/// What a holder asks: remove this pull request from their claim of `item`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropPrInput {
    /// The item, by local id.
    pub item: ItemId,
    /// The pull request recorded by mistake.
    pub pr: PrRef,
}

/// Removes a pull request the caller recorded on their claim by mistake. With others left, whether
/// more follow is worked out again where nobody said. With none left the claim is worked on again,
/// seen now, and a debt holder among the claims it holds areas for is asked to hand over what
/// another claim waits for.
pub struct DropPr {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
    ref_schemes: Arc<RefSchemeRegistry>,
}

impl DropPr {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
            ref_schemes: deps.ref_schemes.clone(),
        }
    }

    /// Removes the pull request.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item;
    /// [`AppError::DropPr`] when nobody or another member holds it, or the claim did not record
    /// the pull request; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: DropPrInput,
    ) -> Result<ReviewedClaim, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let item = existing_item(&mut work, input.item).await?;
        let current = work.claim(actor.project, item.id).await?;
        let request = DropRequest {
            by: actor.member,
            pr: input.pr.clone(),
        };
        let settled = match decide_drop_pr(current.as_ref(), &request, now) {
            Ok(settled) => settled,
            Err(reason) => return Err(refuse(&mut work, reason).await),
        };
        let settings = work.project_settings(&self.hot_rules).await?;
        let claim = reckoned_now(&mut work, settled.claim().clone(), &settings).await?;
        work.save_claim(actor.project, &claim).await?;
        work.record(
            now,
            EventKind::PrDropped(PrReported {
                item: item.id,
                member: actor.member,
                pr: input.pr,
            }),
        )
        .await?;
        if claim.is_working() {
            work.record(
                now,
                EventKind::ReviewEnded(event::ReviewEnded {
                    item: item.id,
                    member: actor.member,
                    by: Some(actor.member),
                }),
            )
            .await?;
            Announcer {
                ids: &*self.ids,
                schemes: &self.ref_schemes,
                settings: &settings,
                now,
            }
            .announce_due(&mut work)
            .await?;
            Handovers {
                ids: &*self.ids,
                schemes: &self.ref_schemes,
                settings: &settings,
                now,
            }
            .settle(&mut work)
            .await?;
        }
        let reviewed = ReviewedClaim {
            claim: Names::load(&mut work).await?.claim(claim)?,
            item: ItemName::of(&item, &self.ref_schemes),
        };
        work.commit(&*self.notifier).await?;
        Ok(reviewed)
    }
}

/// A claim in review as an integration watches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewClaim {
    /// The claim and its holder's handle.
    pub claim: NamedClaim,
    /// The item.
    pub item: ItemName,
    /// The pull requests it recorded, in order.
    pub prs: BTreeSet<PrRef>,
    /// Since when it is in review.
    pub since: OffsetDateTime,
    /// Whether more pull requests of the item follow these.
    pub more: bool,
}

/// Lists the claims in review with the pull requests they recorded, so an integration knows which
/// pull requests to watch.
pub struct ReviewClaims {
    store: Arc<dyn Store>,
    ref_schemes: Arc<RefSchemeRegistry>,
}

impl ReviewClaims {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            ref_schemes: deps.ref_schemes.clone(),
        }
    }

    /// The claims in review, ordered by item.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for a member who is neither an integration nor an admin;
    /// [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor) -> Result<Vec<ReviewClaim>, AppError> {
        actor.require_import()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let claims = work.claims(actor.project).await?;
        let names = Names::load(&mut work).await?;
        let mut listed = Vec::new();
        for claim in claims {
            let Some(review) = claim.state.review().cloned() else {
                continue;
            };
            let item = existing_item(&mut work, claim.item).await?;
            listed.push(ReviewClaim {
                prs: review.prs().clone(),
                since: review.since(),
                more: review.more(),
                item: ItemName::of(&item, &self.ref_schemes),
                claim: names.claim(claim)?,
            });
        }
        work.commit_reading_quietly().await?;
        Ok(listed)
    }
}

/// The status of the pull requests of one repository into one base branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrStatusView {
    /// Whether the project wants the repository's pull requests to get a status at all.
    pub enabled: bool,
    /// The name the status is filed under.
    pub context: StatusContext,
    /// Failure while a held slot freezes the base branch, success otherwise.
    pub state: PrState,
    /// The description shown with it.
    pub description: String,
}

/// What a pull-request status is asked for: a repository, by its id or its remote's path, and the
/// base branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrStatusQuery {
    /// The repository as named.
    pub repo: String,
    /// The base branch (`main` or `refs/heads/main`).
    pub base: String,
}

/// Computes the status a forge shows on pull requests into a base branch, from the slots and the
/// settings, after applying what time changed about the slots.
pub struct ReadPrStatus {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
}

impl ReadPrStatus {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
        }
    }

    /// The status now.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for a member who is neither an integration nor an admin;
    /// [`AppError::NotFound`] for a repository the project does not list or a base that is no
    /// branch; [`TrackerRefused::OwnsForge`] while the project's tracker reads its pull requests
    /// itself; [`AppError::Store`] when the store fails.
    ///
    /// [`TrackerRefused::OwnsForge`]: crate::error::TrackerRefused::OwnsForge
    pub async fn execute(
        &self,
        actor: &Actor,
        query: PrStatusQuery,
    ) -> Result<PrStatusView, AppError> {
        actor.require_import()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut scene = Scene::load(&mut work, &self.hot_rules, now).await?;
        outside_forge_refused(&scene.settings)?;
        scene.save(&mut work, &*self.ids, now).await?;
        let view = Self::view(&mut work, &scene, &query.repo, &query.base).await?;
        work.commit_reading(&*self.notifier).await?;
        Ok(view)
    }

    /// The status of the pull requests of `repo` (its id or its remote's path) into `base`, as
    /// `scene` stands, read in `work`.
    ///
    /// # Errors
    /// [`AppError::NotFound`] for a repository the project does not list or a base that is no
    /// branch; [`AppError::Store`] when the store fails.
    pub(crate) async fn view(
        work: &mut Work,
        scene: &Scene,
        repo: &str,
        base: &str,
    ) -> Result<PrStatusView, AppError> {
        let repo = scene
            .settings
            .repo_named(repo)
            .ok_or_else(|| AppError::NotFound(Missing::Repository(repo.to_owned())))?;
        let base = repo
            .branch(base)
            .ok_or_else(|| AppError::NotFound(Missing::Branch(base.to_owned())))?;
        let settings = repo.pr_status.clone();
        let status = pr_status(&base, scene.catalog(), &scene.board);
        let holder = match &status.freeze {
            Some(freeze) => Some(Names::load(work).await?.handle(freeze.holder)?),
            None => None,
        };
        Ok(PrStatusView {
            enabled: settings.enabled,
            context: settings.context,
            state: status.state,
            description: status.description(settings.describe_holder, holder.as_ref()),
        })
    }
}

#[cfg(test)]
mod tests;
