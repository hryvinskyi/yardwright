//! The forge: the pull requests of the tracker's repositories reaching yw, one pass over each
//! project that names a tracker, as the service runs it on a schedule.
//!
//! For each repository the pass first lists the pull requests changed since the last listing,
//! the most recently changed first and back to ten minutes before where the last one left off, so
//! nothing changed while it read is missed; the very first listing reads only the open ones. Each
//! one listed is handled oldest first, in a unit of its own that also moves the listing's place,
//! so a pass that stops keeps what it handled. Then it reads, alone and with the version tag of
//! the last answer, each pull request a claim in review waits for and each open one a member
//! opened; one that ended and whose end is recorded is read without the tag.
//!
//! A merge or a close yw has not recorded is recorded as an outside forge's report records it:
//! once, however many passes see it, and however long ago it happened. A claim that records the
//! pull request after that waits for an end yw knows already, so the next pass records the end
//! again, which settles that claim, and the passes after it record nothing. A merge carries the
//! files it changed, read first, and names its branch only when the branch lives in the pull
//! request's own repository. Whether an open pull request merges cleanly is recorded when it
//! changed; an answer the tracker is still working out is read again at the next pass. Every read
//! is made under the reader's token, within what is left of its allowance, before the unit that
//! stores it.
//!
//! An open pull request that is no draft is recorded on its author's claims on its very branch, as
//! they would record it: nobody has to name it. That is done once for as long as it stays open, so a
//! holder who works on again afterwards is left alone, and whichever came first, the pull request or
//! the claim that names its branch. While no live claim is on its branch, it is recorded on the one
//! claim whose item or issue its branch names by number, or whose issue its title does: only when that
//! number fits no other live claim, whoever holds it, and no run holds the claim. The first one of a
//! claim with branches in several repositories says that more follow, so its merge does not complete
//! the item. One from a branch the repository protects or merges into by default proposes many
//! people's work, and is recorded on no claim; while the default branch is not known, none is
//! recorded. A claim that changed meanwhile, so that it takes no pull request any more, leaves its
//! pull request to the next pass.
//!
//! Then the pass writes, on the head of each open pull request a member opened, the commit status
//! the server decides for the repository and its base, where the repository wants one: once per
//! change of its state or description, under the reader's token. A status the server no longer
//! stands behind — the repository stopped wanting one, its context changed, the author left — is
//! taken back with one success, and a success is only forgotten. A pass writes at most
//! [`MOST_STATUSES_A_PASS`] statuses over every repository, and none once the reader's token
//! made [`MOST_WRITES_AN_HOUR`] writes in the last hour, whatever made them, nor once the reader
//! deleted or replaced the token the pass runs under; every status written counts in that token's
//! write ledger.
//!
//! It measures each branch of the live claims once against its base — the base of the open pull
//! request from the repository's own branch of that name, else the repository's default branch —
//! asked with the tag of the last comparison, and records what changed as the footprint of every
//! claim on the branch; an unchanged comparison records nothing. While a claim on the branch has no
//! footprint of it, the comparison is asked without the tag. A branch a pull request merged into
//! that base is compared only once it moved past the commit it was merged at or an open pull request
//! proposes it again; the pass asks the tracker where it stands, and until then all it changed is in
//! the base and no claim on it keeps a footprint of it. A branch the tracker no longer has keeps its
//! last footprint, merged or not, since it may have held more than was merged. And it ends each slot
//! hold that waits for a workflow run once the latest run of that workflow for the hold's commit
//! completed, as an outside forge's report of the run ends it.
//!
//! While a project's tracker reads its pull requests, the routes an outside forge reports them
//! through refuse its reports, so nothing is heard twice.
//!
//! [`MOST_STATUSES_A_PASS`]: yw_domain::tracker::MOST_STATUSES_A_PASS
//! [`MOST_WRITES_AN_HOUR`]: yw_domain::tracker::MOST_WRITES_AN_HOUR

mod default_branch;
mod footprints;
mod holds;
mod proposals;
mod pulls;
mod record;
mod reviews;
mod statuses;

use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::settings::{ProjectSettings, TrackerSettings};
use yw_domain::tracker::{TrackerPass, TrackerRepo};

use self::footprints::FootprintsStep;
use self::holds::HoldsStep;
use self::proposals::ProposalsStep;
use self::pulls::PullsStep;
use self::reviews::ReviewsStep;
use self::statuses::StatusesStep;
use crate::dependencies::Dependencies;
use crate::error::{AppError, TrackerRefused};
use crate::ports::{Clock, EventNotifier, IdGen, Store, TrackerCredentials, TrackerForge};
use crate::use_cases::radar::RecordFootprint;
use crate::use_cases::reader_pass::{PassStep, PassesReport, ReaderPasses, ReadingPass};
use crate::use_cases::report_pr_state::ReportPrState;
use crate::use_cases::review::{ReportPr, StartReview};
use crate::use_cases::slots::SlotRunFinished;

/// Refuses an outside forge's report to a project whose tracker reads its pull requests itself.
///
/// # Errors
/// [`TrackerRefused::OwnsForge`] when `settings` name a tracker.
pub(crate) fn outside_forge_refused(settings: &ProjectSettings) -> Result<(), AppError> {
    if settings.tracker().is_some() {
        return Err(TrackerRefused::OwnsForge.into());
    }
    Ok(())
}

/// The name the place of the listing of `repo`'s pull requests is kept under.
pub(crate) fn listing_source(repo: &TrackerRepo) -> String {
    format!("pulls {repo}")
}

/// What every step of the forge works with.
pub(crate) struct Forge {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
    reads: Arc<dyn TrackerForge>,
    credentials: Arc<dyn TrackerCredentials>,
    merges: ReportPr,
    reviews: StartReview,
    states: ReportPrState,
    footprints: RecordFootprint,
    runs: SlotRunFinished,
}

impl ReadingPass for Forge {
    fn pass(&self) -> TrackerPass {
        TrackerPass::Forge
    }

    fn steps(&self, tracker: &TrackerSettings) -> Vec<Box<dyn PassStep + '_>> {
        let mut steps: Vec<Box<dyn PassStep + '_>> = Vec::new();
        let statuses_written = Arc::new(AtomicUsize::new(0));
        for tracked in tracker.repos() {
            steps.push(Box::new(PullsStep::new(self, tracked.repo.clone())));
            steps.push(Box::new(ReviewsStep::new(self, tracked.repo.clone())));
            steps.push(Box::new(ProposalsStep::new(self, tracked.clone())));
            steps.push(Box::new(StatusesStep::new(
                self,
                tracked.clone(),
                statuses_written.clone(),
            )));
            steps.push(Box::new(FootprintsStep::new(self, tracked.clone())));
            steps.push(Box::new(HoldsStep::new(self, tracked.repo.clone())));
        }
        steps
    }
}

/// Brings the pull requests of the tracker's repositories into yw, as the module says.
pub struct TrackerForgePass {
    passes: ReaderPasses,
    forge: Option<Forge>,
}

impl TrackerForgePass {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self::under(deps, deps.credentials())
    }

    /// The use case, reading and writing under the members' tokens as `credentials` know them.
    fn under(deps: &Dependencies, credentials: Arc<dyn TrackerCredentials>) -> Self {
        Self {
            passes: ReaderPasses::new(deps, credentials.clone()),
            forge: deps.tracker_forge.clone().map(|reads| Forge {
                store: deps.store.clone(),
                clock: deps.clock.clone(),
                ids: deps.ids.clone(),
                notifier: deps.notifier.clone(),
                hot_rules: deps.hot_rules.clone(),
                reads,
                credentials,
                merges: ReportPr::new(deps),
                reviews: StartReview::new(deps),
                states: ReportPrState::new(deps),
                footprints: RecordFootprint::new(deps),
                runs: SlotRunFinished::new(deps),
            }),
        }
    }

    /// Reads every project served here that names a tracker once. A server that cannot read the
    /// tracker reads none.
    ///
    /// # Errors
    /// [`AppError::Store`] when the projects cannot be listed; a project the pass fails in is in
    /// the report instead.
    pub async fn execute(&self) -> Result<PassesReport, AppError> {
        match &self.forge {
            Some(forge) => self.passes.run_all(forge).await,
            None => Ok(PassesReport::default()),
        }
    }
}

#[cfg(test)]
mod tests;
