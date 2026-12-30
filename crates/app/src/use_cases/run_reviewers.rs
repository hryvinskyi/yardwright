//! What the reviewers of a run's pull request say at its lines on the tracker, read for the member
//! whose run it is, under the token of the project's reader. Only a repository the project tracks is
//! read: that token may open others, which are not the project's. The token is the one the reading
//! passes work under, so what this read leaves of its allowance is kept, and nothing is asked while
//! the token is paused or nearly spent.

use std::sync::Arc;

use time::Duration;

use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::review::PrRef;
use yw_domain::run::{KeptRun, RunKey};
use yw_domain::settings::TrackerSettings;
use yw_domain::tracker::TokenAllowance;

use super::run_steps::own_run;
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{
    Clock, IssueAt, ReviewReader, ReviewTalks, Store, TrackerCredentials, TrackerError,
};
use crate::publishing::from_credentials;
use crate::use_cases::common::tracked_pull;
use crate::work::Work;

/// How long the tracker is waited for: less than the server takes for a request, and than a page
/// waits for its answer, so that whoever asked is told the tracker did not answer.
const ANSWERS_WITHIN: Duration = Duration::seconds(8);

/// What there is to read of the reviewers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewersSaid {
    /// The run has no open pull request.
    NoPull,
    /// yw does not read that pull request: the project tracks no such repository, or its reader has
    /// no token yw can use.
    NotRead(PrRef),
    /// The tracker did not answer, or is not asked for a while to spare the reader's token.
    Unanswered(PrRef),
    /// What they said.
    Said(PrRef, ReviewTalks),
}

/// Reads what the reviewers of runs say.
pub struct RunReviewers {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
    credentials: Arc<dyn TrackerCredentials>,
    reviews: Option<Arc<dyn ReviewReader>>,
}

impl RunReviewers {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self::under(deps, deps.credentials())
    }

    /// The use case, reading under the members' tokens as `credentials` know them.
    fn under(deps: &Dependencies, credentials: Arc<dyn TrackerCredentials>) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
            credentials,
            reviews: deps.review_reader.clone(),
        }
    }

    /// What the reviewers of the caller's run said.
    ///
    /// # Errors
    /// [`AppError::NotFound`] for a run nobody reported and for another member's, in the same
    /// words; [`AppError::Store`] when the store fails.
    pub async fn read(&self, actor: &Actor, run: RunKey) -> Result<ReviewersSaid, AppError> {
        let project = actor.project;
        let (pull, reader) = {
            let mut work = Work::begin_reading_for(&*self.store, actor).await?;
            let kept = own_run(&mut work, actor, run).await?;
            let Some(pull) = pull_of(&mut work, &kept).await? else {
                return Ok(ReviewersSaid::NoPull);
            };
            let settings = work.project_settings(&self.hot_rules).await?;
            let reader = match settings.tracker().filter(|tracker| tracks(tracker, &pull)) {
                Some(tracker) => work.member_by_handle(project, tracker.reader()).await?,
                None => None,
            };
            (pull, reader)
        };
        let (Some(reviews), Some(reader), Some(at)) = (&self.reviews, reader, place_of(&pull))
        else {
            return Ok(ReviewersSaid::NotRead(pull));
        };
        let token = self
            .credentials
            .usable_token(project, reader.id)
            .await
            .map_err(from_credentials)?;
        let Some(token) = token else {
            return Ok(ReviewersSaid::NotRead(pull));
        };
        let now = self.clock.now();
        let known = {
            let mut read = self.store.read().await?;
            read.tracker_allowance(project, reader.id).await?
        };
        if known.is_some_and(|left| left.paused_at(now).is_some() || left.reading_low(now)) {
            return Ok(ReviewersSaid::Unanswered(pull));
        }
        match reviews
            .review_talks(&token.token, &at, ANSWERS_WITHIN)
            .await
        {
            Ok(read) => {
                let left = read.allowance;
                self.keep_allowance(project, reader.id, |known| {
                    known.answered(left.rest, left.graphql)
                })
                .await?;
                Ok(ReviewersSaid::Said(pull, read.value))
            }
            Err(error) => {
                tracing::info!(pr = %pull, %error, "what the reviewers of a run's pull request said could not be read");
                if let TrackerError::RateLimited {
                    retry_after,
                    secondary,
                } = error
                {
                    self.keep_allowance(project, reader.id, |known| {
                        known.paused(now, retry_after, secondary)
                    })
                    .await?;
                }
                Ok(ReviewersSaid::Unanswered(pull))
            }
        }
    }

    /// Keeps what `change` makes of what is known of the reader's token.
    async fn keep_allowance(
        &self,
        project: ProjectId,
        reader: MemberId,
        change: impl FnOnce(TokenAllowance) -> TokenAllowance + Send,
    ) -> Result<(), AppError> {
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        let known = work
            .tracker_allowance(project, reader)
            .await?
            .unwrap_or_else(|| TokenAllowance::fresh(reader));
        work.put_tracker_allowance(project, &change(known)).await?;
        work.commit_reading_quietly().await
    }
}

/// The open pull request `run` made: of those recorded on a claim the run took, the one recorded
/// first, since a run records its own before its member adds another to the claim. What another
/// claim on the same item records is not the run's.
async fn pull_of(work: &mut Work, run: &KeptRun) -> Result<Option<PrRef>, AppError> {
    let project = work.project_id();
    for item in run.report.items.all() {
        let claim = work.claim(project, item.item).await?;
        let Some(claim) = claim.filter(|claim| run.took(&claim.instance())) else {
            continue;
        };
        let links = work.computed_links(project, item.item).await?;
        if let Some(pull) = links.open_pull(&claim.state) {
            return Ok(Some(pull.clone()));
        }
    }
    Ok(None)
}

/// Whether the project's tracker reads the repository of `pull`.
fn tracks(tracker: &TrackerSettings, pull: &PrRef) -> bool {
    place_of(pull).is_some_and(|at| {
        tracker
            .repos()
            .iter()
            .any(|tracked| tracked.repo == at.repo)
    })
}

/// Where the tracker has `pull`.
fn place_of(pull: &PrRef) -> Option<IssueAt> {
    tracked_pull(pull).map(|(repo, number)| IssueAt { repo, number })
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use yw_domain::ids::ItemId;
    use yw_domain::run::{RunItem, RunItems, RunReport, RunStanding, RunState};
    use yw_domain::tracker::AllowanceLeft;

    use super::*;
    use crate::ports::Allowance;
    use crate::use_cases::testing::credentials::{MadeUpTokens, made_up_token};
    use crate::use_cases::testing::{Env, Person};
    use crate::use_cases::{
        ClaimItem, ClaimItemInput, Release, ReportedRuns, StartReview, StartReviewInput,
    };

    fn key() -> RunKey {
        RunKey::parse("r-0123456789ab").unwrap()
    }

    fn pull(text: &str) -> PrRef {
        PrRef::parse(text).unwrap()
    }

    /// `who` claims `item` and records these pull requests on the claim; answers when they took it.
    async fn proposes(env: &Env, who: &Person, item: ItemId, pulls: &[&str]) -> OffsetDateTime {
        let input = ClaimItemInput {
            branches: Default::default(),
            wide: None,
            item,
            session: who.session,
            areas: Vec::new(),
            kind: None,
        };
        let claims = ClaimItem::new(&env.deps);
        claims.execute(&who.actor, input).await.unwrap();
        for text in pulls {
            let input = StartReviewInput {
                item,
                pr: pull(text),
                more: true,
                head: None,
            };
            let reviews = StartReview::new(&env.deps);
            reviews.execute(&who.actor, input).await.unwrap();
        }
        let mut read = env.deps.store.read().await.unwrap();
        let claim = read.claim(env.project, item).await.unwrap().unwrap();
        claim.claimed_at
    }

    /// Bob's run on an item of a project that tracks `acme/widgets`, with these pull requests on
    /// the claim it took, the first of them its own.
    async fn run_with(pulls: &[&str]) -> (Env, ItemId) {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#7").await;
        let claimed_at = proposes(&env, &env.bob, item, pulls).await;
        let report = RunReport {
            seq: 1,
            standing: RunStanding {
                state: RunState::Implementing,
                held_up: false,
                round: 1,
                checks: None,
            },
            reason: None,
            items: RunItems::new(vec![RunItem {
                item,
                claimed_at: Some(claimed_at),
            }])
            .unwrap(),
            machine: None,
            spending: None,
            story: None,
            pipeline: None,
            sessions: None,
            began: None,
            drift: None,
        };
        let runs = ReportedRuns::new(&env.deps);
        let bob = &env.bob.actor;
        runs.report(bob, key(), report).await.unwrap();
        env.read_the_tracker().await;
        (env, item)
    }

    /// What Bob reads while the project's reader has a token yw can use, when `usable`.
    async fn read(env: &Env, usable: bool) -> ReviewersSaid {
        let tokens = MadeUpTokens(move || Ok(usable.then_some(1)));
        let reviewers = RunReviewers::under(&env.deps, Arc::new(tokens));
        reviewers.read(&env.bob.actor, key()).await.unwrap()
    }

    #[tokio::test]
    async fn the_reviewers_of_the_runs_own_pull_request_are_read_with_the_readers_token() {
        let (env, _) = run_with(&["acme/widgets#9", "acme/widgets#12"]).await;
        let own = pull("acme/widgets#9");
        let talks = ReviewTalks {
            talks: Vec::new(),
            more: true,
        };
        let forge = &env.fakes.forge;
        forge.put_talks(&place_of(&own).unwrap(), talks.clone());
        assert_eq!(
            read(&env, true).await,
            ReviewersSaid::Said(own.clone(), talks)
        );
        assert_eq!(forge.calls()[0].token, made_up_token(1));
        forge.fail_next(TrackerError::TimedOut);
        assert_eq!(read(&env, true).await, ReviewersSaid::Unanswered(own));
    }

    #[tokio::test]
    async fn what_another_claim_on_the_same_item_proposes_is_not_the_runs() {
        let (env, item) = run_with(&[]).await;
        let releases = Release::new(&env.deps);
        releases.execute(&env.bob.actor, item).await.unwrap();
        env.advance(Duration::minutes(5));
        proposes(&env, &env.bob, item, &["acme/widgets#9"]).await;
        assert_eq!(read(&env, true).await, ReviewersSaid::NoPull);
    }

    #[tokio::test]
    async fn the_readers_token_is_spared_while_little_is_left_of_it_and_while_the_tracker_waits() {
        let (env, _) = run_with(&["acme/widgets#9"]).await;
        let own = pull("acme/widgets#9");
        let said = ReviewersSaid::Said(own.clone(), ReviewTalks::default());
        let unanswered = ReviewersSaid::Unanswered(own);
        let forge = &env.fakes.forge;

        forge.leaves(Allowance {
            graphql: AllowanceLeft {
                remaining: Some(3),
                reset_at: Some(env.now() + Duration::hours(1)),
            },
            ..Allowance::UNSAID
        });
        assert_eq!(read(&env, true).await, said);
        assert_eq!(read(&env, true).await, unanswered);
        assert_eq!(forge.calls().len(), 1, "what is left is for the writes");

        env.advance(Duration::hours(2));
        forge.leaves(Allowance::UNSAID);
        forge.fail_next(TrackerError::RateLimited {
            retry_after: Some(Duration::minutes(10)),
            secondary: true,
        });
        assert_eq!(read(&env, true).await, unanswered);
        assert_eq!(read(&env, true).await, unanswered);
        assert_eq!(forge.calls().len(), 2, "nothing is asked during the wait");

        env.advance(Duration::hours(1));
        assert_eq!(read(&env, true).await, said);
    }

    #[tokio::test]
    async fn the_tracker_is_asked_only_about_what_the_project_tracks_and_with_a_token() {
        let unread = |text: &str| ReviewersSaid::NotRead(PrRef::parse(text).unwrap());
        for (pulls, usable, said) in [
            (&[][..], true, ReviewersSaid::NoPull),
            (&["globex/secrets#1"], true, unread("globex/secrets#1")),
            (&["acme/widgets#9"], false, unread("acme/widgets#9")),
        ] {
            let (env, _) = run_with(pulls).await;
            assert_eq!(read(&env, usable).await, said, "{pulls:?}");
            assert!(env.fakes.forge.calls().is_empty(), "{pulls:?}");
        }
    }

    #[tokio::test]
    async fn another_members_run_does_not_exist() {
        let (env, _) = run_with(&["acme/widgets#9"]).await;
        let reviewers = RunReviewers::new(&env.deps);
        let refused = reviewers.read(&env.alice.actor, key()).await.unwrap_err();
        assert_eq!(refused.code(), "not_found");
    }
}
