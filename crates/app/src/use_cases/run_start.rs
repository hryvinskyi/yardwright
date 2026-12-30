//! Whether a run may begin on an item now, as it is decided when a member asks for the run and
//! again when their machine is about to begin it.

use std::collections::BTreeSet;

use time::OffsetDateTime;

use yw_domain::claim::Claim;
use yw_domain::handle::Handle;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{ItemId, MemberId};
use yw_domain::item::ItemStatus;
use yw_domain::repo::RepoId;
use yw_domain::review::{PrRef, Review};
use yw_domain::run::KeptRun;
use yw_domain::run::listener::RunListener;
use yw_domain::run::order::{AskedStart, ItemDigest, StartRefused, decide_start};
use yw_domain::run::start_point::{FromPull, PullWay, StartsFrom};
use yw_domain::session::CheckoutToken;
use yw_domain::settings::ProjectSettings;

use crate::error::{AppError, RunOrderRefused};
use crate::evidence::digest_of_item;
use crate::named::Names;
use crate::use_cases::common::existing_item;
use crate::work::Work;

/// An item as it is when a run of it is asked for or about to begin.
pub(super) struct StartScene {
    /// The project's settings.
    pub(super) settings: ProjectSettings,
    /// What the item says to do.
    digest: ItemDigest,
    member: MemberId,
    shut: Option<ItemStatus>,
    claim: Option<(Claim, Handle)>,
    own_runs: Vec<KeptRun>,
}

impl StartScene {
    /// Reads the item inside `work`, with the claim on it and the runs of `member` that work on it.
    ///
    /// # Errors
    /// [`AppError::NotFound`] for an unknown item; [`AppError::StoredSettings`] and
    /// [`AppError::Store`] when what is stored cannot be read.
    pub(super) async fn read(
        work: &mut Work,
        hot_rules: &HotRuleRegistry,
        member: MemberId,
        item: ItemId,
    ) -> Result<Self, AppError> {
        let project = work.project_id();
        let settings = work.project_settings(hot_rules).await?;
        let opening = existing_item(work, item)
            .await?
            .claim_opening(settings.tracker());
        let files = work.files_of(project, item).await?;
        let digest = digest_of_item(work.aggregate(item).await?.state(), &files)?;
        let claim = match work.claim(project, item).await? {
            Some(claim) => {
                let holder = Names::load(work).await?.handle(claim.member)?;
                Some((claim, holder))
            }
            None => None,
        };
        let mut own_runs = work.runs_on_items(project, &BTreeSet::from([item])).await?;
        own_runs.retain(|run| run.member == member);
        Ok(Self {
            settings,
            digest,
            member,
            shut: opening.err().map(|shut| shut.status),
            claim,
            own_runs,
        })
    }

    /// Why no run of an item that said `seen` begins now where `begins` says; `None` when nothing is in
    /// its way. A closed item is refused in the words a claim of it is.
    pub(super) fn refusal(
        &self,
        seen: &ItemDigest,
        begins: Option<BeginsIn<'_>>,
        now: OffsetDateTime,
    ) -> Option<AppError> {
        if let Some(status) = self.shut {
            return Some(AppError::ItemClosed { status });
        }
        let claim = self.claim.as_ref();
        let asked = AskedStart {
            by: self.member,
            seen,
            from: begins.and_then(|begins| self.known(begins)),
        };
        let decided = decide_start(
            &asked,
            claim.map(|(claim, _)| claim),
            &self.own_runs,
            &self.digest,
            now,
        );
        let refused = match (decided.err()?, claim) {
            (StartRefused::Held { by }, Some((_, holder))) if by != self.member => {
                RunOrderRefused::Held {
                    holder: holder.clone(),
                }
            }
            (StartRefused::Held { .. }, _) => RunOrderRefused::OwnClaim,
            (StartRefused::InReview { pull }, _) => RunOrderRefused::InReview { pull },
            (StartRefused::AtWork { run, machine }, _) => RunOrderRefused::AtWork {
                run,
                host: machine.map(|machine| machine.host),
            },
            (StartRefused::WaitsThere { pull, run, machine }, _) => RunOrderRefused::WaitsThere {
                run,
                host: machine.map(|machine| machine.host),
                pull,
            },
            (StartRefused::Changed, _) => RunOrderRefused::Changed,
        };
        Some(refused.into())
    }

    /// The pull request a run begins from, when the claim on the item has it in review or a run of the
    /// member on the item shows its work in it.
    fn known(&self, begins: BeginsIn<'_>) -> Option<(&PrRef, PullWay)> {
        let review = self
            .claim
            .as_ref()
            .and_then(|(claim, _)| claim.state.review());
        let in_review = review.into_iter().flat_map(Review::prs);
        let stories = self
            .own_runs
            .iter()
            .filter_map(|run| run.report.story.as_ref());
        let shown = stories.map(|story| &story.pull);
        let pull = in_review.chain(shown).find(|pull| {
            let repo = self.settings.repo_of_pr(pull);
            pull.number() == begins.pull.number.get()
                && repo.is_some_and(|repo| repo.id == *begins.repository)
        })?;
        Some((pull, begins.pull.way))
    }
}

/// The pull request a run is to begin from, in the repository of the checkout it is to work in.
#[derive(Clone, Copy)]
pub(super) struct BeginsIn<'a> {
    pull: &'a FromPull,
    repository: &'a RepoId,
}

impl<'a> BeginsIn<'a> {
    /// The pull request of `from`, whose number is one of the repository that the `checkout` among the
    /// `heard` has. `None` when the run begins elsewhere.
    ///
    /// # Errors
    /// [`RunOrderRefused::NobodyListens`] for a checkout that is not among them: which pull request the
    /// number names is not known then.
    pub(super) fn of(
        from: Option<&'a StartsFrom>,
        checkout: &CheckoutToken,
        heard: &'a [RunListener],
    ) -> Result<Option<Self>, RunOrderRefused> {
        let pull = match from {
            Some(StartsFrom::Pull(pull)) => pull,
            Some(StartsFrom::Run(_)) | None => return Ok(None),
        };
        let listener = heard
            .iter()
            .find(|one| one.checkout == *checkout)
            .ok_or(RunOrderRefused::NobodyListens { host: None })?;
        let repository = &listener.repository;
        Ok(Some(Self { pull, repository }))
    }
}
