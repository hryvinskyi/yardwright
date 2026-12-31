//! The open pull requests of one repository nobody recorded yet, each recorded on the claims whose
//! work it proposes, or on the one claim whose item it names, as the module of the forge says. It
//! reads what the pass stored, never the tracker.

use std::collections::BTreeMap;

use async_trait::async_trait;

use yw_domain::claim::Claim;
use yw_domain::ids::{ItemId, MemberId, ProjectId};
use yw_domain::item::{ExternalRef, ItemStatus};
use yw_domain::radar::BranchName;
use yw_domain::review::{
    ClaimedIssue, NamingPull, NumberedItem, PrRef, ReviewRequest, Says, claim_named_by,
    claims_proposed_by,
};
use yw_domain::settings::TrackedRepo;

use super::Forge;
use super::record::pr_of;
use crate::error::AppError;
use crate::ports::{SeenPull, Tx};
use crate::records::{ItemFilter, ItemRecord};
use crate::use_cases::reader_pass::logins::Logins;
use crate::use_cases::reader_pass::{PassRun, PassStep, StepResult};
use crate::use_cases::what_follows::nobody_says;
use crate::work::Work;

/// Records one repository's open pull requests on the claims whose work they propose.
pub(super) struct ProposalsStep<'a> {
    forge: &'a Forge,
    tracked: TrackedRepo,
}

/// A pull request to keep as recorded, and where to record it first.
struct Proposal {
    seen: SeenPull,
    pr: PrRef,
    /// The work it proposes; `None` when a claim records it already.
    of: Option<Proposed>,
}

/// The work of a member that a pull request from one branch proposes.
struct Proposed {
    author: MemberId,
    branch: BranchName,
    /// The items of their claims it is recorded on.
    items: Vec<ItemId>,
}

/// The items of the project that are not closed.
async fn open_items(read: &mut dyn Tx, project: ProjectId) -> Result<Vec<ItemRecord>, AppError> {
    let mut open = Vec::new();
    for status in [ItemStatus::Open, ItemStatus::Claimed] {
        let filter = ItemFilter {
            status: Some(status),
            ..ItemFilter::default()
        };
        open.extend(read.items(project, &filter).await?);
    }
    Ok(open)
}

impl<'a> ProposalsStep<'a> {
    pub(super) const fn new(forge: &'a Forge, tracked: TrackedRepo) -> Self {
        Self { forge, tracked }
    }

    /// The pull requests to record now, those of the default branch among them.
    async fn proposals(&self, run: &PassRun<'_>) -> Result<Vec<Proposal>, AppError> {
        let repo = &self.tracked.repo;
        let mut read = self.forge.store.read().await?;
        let mut waiting = read.open_forge_pulls(run.project, repo).await?;
        waiting.retain(|seen| !seen.recorded && !seen.pull.draft);
        if waiting.is_empty() {
            return Ok(Vec::new());
        }
        let logins = Logins::of(&read.members(run.project).await?);
        let now = self.forge.clock.now();
        let stale_after = run.settings.stale_after();
        let live: Vec<Claim> = read
            .claims(run.project)
            .await?
            .into_iter()
            .filter(|claim| claim.is_live(now, stale_after))
            .collect();
        let held = live.iter().map(|claim| claim.item).collect();
        let references: BTreeMap<ItemId, ExternalRef> = read
            .items_of(run.project, &held)
            .await?
            .into_iter()
            .filter_map(|item| Some((item.id, item.external_ref?)))
            .collect();
        let claimed: Vec<ClaimedIssue<'_>> = live
            .iter()
            .map(|claim| ClaimedIssue {
                claim,
                reference: references.get(&claim.item),
            })
            .collect();
        let default = read.forge_default_branch(run.project, repo).await?;
        let mut proposals = Vec::new();
        let mut open: Option<Vec<ItemRecord>> = None;
        for seen in waiting {
            let pr = pr_of(&seen.pull)?;
            if live.iter().any(|claim| claim.state.records(&pr)) {
                proposals.push(Proposal { seen, pr, of: None });
                continue;
            }
            let Some(spec) = run.settings.repo_of_pr(&pr) else {
                continue;
            };
            let own = seen.pull.own_branch();
            let Some(branch) = own.filter(|branch| !spec.protects(branch)) else {
                continue;
            };
            let Some(author) = seen
                .pull
                .author
                .as_ref()
                .and_then(|login| logins.member(login))
            else {
                continue;
            };
            let named = NamingPull {
                author,
                listed: &spec.id,
                repo,
                branch: &branch,
                title: seen.pull.title.as_ref(),
                default: default.as_ref().map(|default| &default.name),
            };
            let mut items: Vec<ItemId> = claims_proposed_by(&live, author, &spec.id, &branch)
                .into_iter()
                .map(|claim| claim.item)
                .collect();
            if let Some(naming) = claim_named_by(&claimed, &named, run.settings) {
                let open = match &mut open {
                    Some(open) => open,
                    unread => unread.insert(open_items(&mut *read, run.project).await?),
                };
                let numbered = open.iter().map(|item| NumberedItem {
                    item: item.id,
                    reference: item.external_ref.as_ref(),
                });
                items.extend(naming.is_meant_among(numbered).then_some(naming.claim.item));
            }
            if !items.is_empty() {
                let of = Some(Proposed {
                    author,
                    branch,
                    items,
                });
                proposals.push(Proposal { seen, pr, of });
            }
        }
        Ok(proposals)
    }

    /// Records `proposal` on the claims it names, all of them or none, and keeps it as recorded. One
    /// that a run took meanwhile takes none: the pull request is left to the next pass.
    async fn record(&self, run: &PassRun<'_>, proposal: Proposal) -> Result<(), AppError> {
        let forge = self.forge;
        let Proposal { seen, pr, of } = proposal;
        let mut work = Work::begin_unattended(&*forge.store, run.project).await?;
        if let Some(Proposed {
            author,
            branch,
            items,
        }) = of
        {
            for item in items {
                // A claim that ended meanwhile is refused when the pull request is recorded on it.
                let more = match work.claim(run.project, item).await? {
                    Some(claim) if claim.run.is_some() => return Ok(()),
                    Some(claim) => nobody_says(&mut work, &claim).await?,
                    None => Says::Nobody {
                        delivered: Vec::new(),
                    },
                };
                let request = ReviewRequest {
                    item,
                    by: author,
                    pr: pr.clone(),
                    more,
                };
                let (head, now) = (Some(branch.clone()), forge.clock.now());
                forge
                    .reviews
                    .record(&mut work, request, head, now, run.settings)
                    .await?;
            }
        }
        let kept = SeenPull {
            recorded: true,
            ..seen
        };
        work.put_forge_pull(run.project, &kept).await?;
        work.commit(&*forge.notifier).await
    }
}

#[async_trait]
impl PassStep for ProposalsStep<'_> {
    fn name(&self) -> String {
        format!("proposals {}", self.tracked.repo)
    }

    async fn run(&self, run: &mut PassRun<'_>) -> StepResult {
        let proposals = self.proposals(run).await?;
        let default = if proposals.iter().any(|proposal| proposal.of.is_some()) {
            self.forge.default_branch(run, &self.tracked.repo).await?
        } else {
            None
        };
        for proposal in proposals {
            let from = proposal.of.as_ref().map(|of| &of.branch);
            if from.is_some_and(|from| default.as_ref().is_none_or(|default| default == from)) {
                continue;
            }
            let pr = proposal.pr.clone();
            match self.record(run, proposal).await {
                Err(AppError::Review(refused)) => {
                    tracing::info!(%pr, %refused, "a pull request is left to the next pass");
                }
                recorded => recorded?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use time::Duration;

    use yw_domain::commit::CommitSha;
    use yw_domain::event::{EventKind, ReviewEnded};
    use yw_domain::member::ExternalLogin;
    use yw_domain::run::foreign_line::ForeignLine;
    use yw_domain::tracker::{IssueNumber, PullEnd, TrackerRepo};

    use super::super::TrackerForgePass;
    use super::*;
    use crate::ports::{ForgePull, PullRead, TrackerError};
    use crate::use_cases::testing::credentials::MadeUpTokens;
    use crate::use_cases::testing::{Env, TRACKED, document};
    use crate::use_cases::{
        ClaimItem, ClaimItemInput, DropPr, DropPrInput, RecordRunReview, Release, RunReview,
        StartReview,
    };

    /// A project that reads its tracker, whose bob signs in there as `bob-gh`.
    async fn project() -> Env {
        let env = Env::new().await;
        let mut tx = env.deps.store.begin().await.unwrap();
        let login = ExternalLogin::parse("bob-gh").unwrap();
        tx.set_external_login(env.project, env.bob.actor.member, &login)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        env.read_the_tracker().await;
        env
    }

    /// Bob's claim on a new item, whose work is on `bob/refunds`.
    async fn claimed(env: &Env, number: u64) -> ItemId {
        claimed_on(env, number, "bob/refunds").await
    }

    async fn claimed_on(env: &Env, number: u64, branch: &str) -> ItemId {
        let item = env.item(&format!("gh:acme/widgets#{number}")).await;
        claim(env, item, branch).await;
        item
    }

    async fn claim(env: &Env, item: ItemId, branch: &str) {
        claim_in(env, item, branch, &["widgets"]).await;
    }

    /// Bob's claim on `item`, whose work is on `branch` in each of `repos`.
    async fn claim_in(env: &Env, item: ItemId, branch: &str, repos: &[&str]) {
        let branch = BranchName::parse(branch).unwrap();
        let named = |repo: &&str| ((*repo).to_owned(), branch.clone());
        ClaimItem::new(&env.deps)
            .execute(
                &env.bob.actor,
                ClaimItemInput {
                    branches: repos.iter().map(named).collect(),
                    item,
                    session: env.bob.session,
                    areas: Vec::new(),
                    wide: None,
                    kind: None,
                },
            )
            .await
            .unwrap();
    }

    /// Bob's pull request 7 from `bob/refunds`, changed by `change`, as the tracker shows it from
    /// now on, and a pass over it.
    async fn read(env: &Env, change: impl FnOnce(&mut ForgePull)) {
        shows(env, change);
        pass(env).await;
    }

    fn shows(env: &Env, change: impl FnOnce(&mut ForgePull)) {
        env.advance(Duration::minutes(5));
        let repo = TrackerRepo::parse("acme/widgets").unwrap();
        let mut pull = ForgePull {
            repo: repo.clone(),
            number: IssueNumber::new(7).unwrap(),
            title: None,
            end: None,
            draft: false,
            merged_at: None,
            updated_at: env.now(),
            author: Some(ExternalLogin::parse("bob-gh").unwrap()),
            head_ref: "bob/refunds".to_owned(),
            head_sha: CommitSha::parse("a1b2c3d4").unwrap(),
            head_repo: Some(repo),
            base_ref: "main".to_owned(),
        };
        change(&mut pull);
        env.fakes.forge.put_pull(PullRead {
            pull,
            mergeable: Some(true),
        });
    }

    async fn pass(env: &Env) {
        let report = TrackerForgePass::under(&env.deps, Arc::new(MadeUpTokens(|| Ok(Some(1)))))
            .execute()
            .await
            .unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
    }

    async fn claim_of(env: &Env, item: ItemId) -> Claim {
        let mut read = env.deps.store.read().await.unwrap();
        read.claim(env.project, item).await.unwrap().unwrap()
    }

    /// Whether the claim of `item` records pull request 7.
    async fn is_recorded(env: &Env, item: ItemId) -> bool {
        let pr = PrRef::parse("acme/widgets#7").unwrap();
        claim_of(env, item).await.state.records(&pr)
    }

    async fn set(env: &Env, settings: &str) {
        let mut tx = env.deps.store.begin().await.unwrap();
        let settings = document(settings);
        tx.put_settings(env.project, &settings).await.unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn a_pull_request_is_recorded_on_the_claims_its_author_works_on_on_its_branch() {
        let env = project().await;
        let (first, second) = (claimed(&env, 1).await, claimed(&env, 2).await);
        read(&env, |_| {}).await;
        assert!(is_recorded(&env, first).await);
        assert!(
            is_recorded(&env, second).await,
            "one pull request delivers both"
        );
    }

    #[tokio::test]
    async fn a_draft_waits_until_it_is_ready_and_a_claim_made_later_is_still_found() {
        let env = project().await;
        let item = claimed(&env, 1).await;
        read(&env, |pull| pull.draft = true).await;
        assert!(!is_recorded(&env, item).await, "a draft asks for no review");
        read(&env, |_| {}).await;
        assert!(is_recorded(&env, item).await);

        let env = project().await;
        read(&env, |_| {}).await;
        let later = claimed(&env, 1).await;
        read(&env, |_| {}).await;
        assert!(is_recorded(&env, later).await);
    }

    #[tokio::test]
    async fn a_pull_request_is_recorded_once_for_as_long_as_it_stays_open() {
        let env = project().await;
        let item = claimed(&env, 1).await;
        read(&env, |_| {}).await;
        Release::new(&env.deps)
            .execute(&env.bob.actor, item)
            .await
            .unwrap();
        claim(&env, item, "bob/refunds").await;
        read(&env, |_| {}).await;
        assert!(
            !is_recorded(&env, item).await,
            "bob works on, and is left alone"
        );

        read(&env, |pull| pull.end = Some(PullEnd::Closed)).await;
        read(&env, |_| {}).await;
        assert!(is_recorded(&env, item).await, "it was opened again");
    }

    #[tokio::test]
    async fn a_pull_request_that_names_a_claims_item_is_recorded_on_it_until_its_holder_drops_it() {
        for (branch, title) in [("bob/42-rates", None), ("bob/rates", Some("Rates (#42)"))] {
            let env = project().await;
            let item = env.item("gh:acme/widgets#42").await;
            claim_in(&env, item, "bob/totals", &[]).await;
            read(&env, |pull| {
                pull.head_ref = branch.to_owned();
                pull.title = title.map(ForeignLine::of);
            })
            .await;
            assert!(is_recorded(&env, item).await, "{branch}");

            let dropped = DropPrInput {
                item,
                pr: PrRef::parse("acme/widgets#7").unwrap(),
            };
            DropPr::new(&env.deps)
                .execute(&env.bob.actor, dropped)
                .await
                .unwrap();
            read(&env, |pull| {
                pull.head_ref = branch.to_owned();
                pull.title = title.map(ForeignLine::of);
            })
            .await;
            assert!(!is_recorded(&env, item).await, "{branch}, dropped");
        }
    }

    #[tokio::test]
    async fn a_claim_made_on_the_default_branch_gets_the_pull_request_that_names_its_item() {
        let env = project().await;
        let item = claimed_on(&env, 42, "main").await;
        read(&env, |pull| pull.head_ref = "bob/42-rates".to_owned()).await;
        // The pass that meets the claim first asks which branch is the default one.
        pass(&env).await;
        assert!(is_recorded(&env, item).await);
    }

    #[tokio::test]
    async fn a_number_that_another_open_item_goes_by_as_well_records_nothing_until_that_is_closed()
    {
        let env = project().await;
        let item = env.item("gh:acme/widgets#42").await;
        claim_in(&env, item, "bob/totals", &[]).await;
        let other = env.item(&format!("gh:acme/widgets#{item}")).await;
        read(&env, |pull| pull.head_ref = format!("bob/{item}-rates")).await;
        assert!(!is_recorded(&env, item).await, "its issue may be meant");

        let mut tx = env.deps.store.begin().await.unwrap();
        tx.set_item_status(env.project, other, ItemStatus::Dropped)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        pass(&env).await;
        assert!(is_recorded(&env, item).await);
    }

    #[tokio::test]
    async fn a_claim_that_a_run_took_during_the_pass_takes_no_pull_request_of_its_members_branch() {
        let env = project().await;
        let item = claimed(&env, 1).await;
        let asked = env.fakes.forge.hold_next_default_branch();
        let given_to_a_run = async {
            asked.arrived().await;
            let owned = Claim {
                run: Some("r-0123456789ab".to_owned()),
                ..claim_of(&env, item).await
            };
            let mut tx = env.deps.store.begin().await.unwrap();
            tx.save_claim(env.project, &owned).await.unwrap();
            tx.commit().await.unwrap();
            asked.release();
        };
        tokio::join!(read(&env, |_| {}), given_to_a_run);
        assert!(!is_recorded(&env, item).await);
    }

    #[tokio::test]
    async fn a_branch_that_gathers_the_work_of_many_proposes_that_of_no_claim() {
        let protecting = TRACKED.replacen(
            r#""remote""#,
            r#""protected_refs": [{"ref": "refs/heads/release/*", "pushers": ["alice"]}], "remote""#,
            1,
        );
        for (branch, recorded) in [("bob/totals", true), ("main", false), ("release/2", false)] {
            let env = project().await;
            set(&env, &protecting).await;
            let item = claimed_on(&env, 1, branch).await;
            read(&env, |pull| pull.head_ref = branch.to_owned()).await;
            assert_eq!(is_recorded(&env, item).await, recorded, "{branch}");
        }
    }

    #[tokio::test]
    async fn no_pull_request_is_recorded_while_the_default_branch_is_not_known() {
        let env = project().await;
        let item = claimed(&env, 1).await;
        let asked = env.fakes.forge.hold_next_default_branch();
        let unanswered = async {
            asked.arrived().await;
            env.fakes.forge.fail_next(TrackerError::TimedOut);
            asked.release();
        };
        tokio::join!(read(&env, |_| {}), unanswered);
        assert!(!is_recorded(&env, item).await);
        pass(&env).await;
        assert!(is_recorded(&env, item).await);
    }

    #[tokio::test]
    async fn a_claim_that_changed_during_the_pass_leaves_its_pull_request_to_the_next() {
        let env = project().await;
        let item = claimed(&env, 1).await;
        let asked = env.fakes.forge.hold_next_default_branch();
        let given_back = async {
            asked.arrived().await;
            let releases = Release::new(&env.deps);
            releases.execute(&env.bob.actor, item).await.unwrap();
            asked.release();
        };
        tokio::join!(read(&env, |_| {}), given_back);
        claim(&env, item, "bob/refunds").await;
        pass(&env).await;
        assert!(is_recorded(&env, item).await);
    }

    /// A project that reads two repositories, the first of which protects `main`, and an item.
    async fn two_repositories() -> (Env, ItemId) {
        let env = project().await;
        let protecting =
            r#""protected_refs": [{"ref": "refs/heads/main", "pushers": ["alice"]}], "remote""#;
        let two = TRACKED
            .replacen(r#""remote""#, protecting, 1)
            .replacen(
                r#""repos": ["#,
                r#""repos": [{"id": "api", "remote": "https://github.com/acme/api"}, "#,
                1,
            )
            .replacen(r#"["acme/widgets"]"#, r#"["acme/widgets", "acme/api"]"#, 1);
        set(&env, &two).await;
        let item = env.item("gh:acme/widgets#1").await;
        (env, item)
    }

    /// Bob's claim on work in both of them.
    async fn claimed_in_two() -> (Env, ItemId) {
        let (env, item) = two_repositories().await;
        claim_in(&env, item, "bob/refunds", &["widgets", "api"]).await;
        (env, item)
    }

    /// Bob's pull request in the other repository, as the tracker shows it from now on, and a pass.
    async fn read_other(env: &Env, end: Option<PullEnd>) {
        read(env, |pull| {
            let repo = TrackerRepo::parse("acme/api").unwrap();
            pull.repo = repo.clone();
            pull.head_repo = Some(repo);
            pull.number = IssueNumber::new(3).unwrap();
            pull.end = end;
        })
        .await;
    }

    async fn is_done(env: &Env, item: ItemId) -> bool {
        let mut read = env.deps.store.read().await.unwrap();
        let item = read.item(env.project, item).await.unwrap().unwrap();
        item.status == ItemStatus::Done
    }

    #[tokio::test]
    async fn a_claim_with_work_in_two_repositories_ends_with_the_merge_of_its_last_pull_request() {
        let merged = || Some(PullEnd::Merged);
        for is_open_beside in [true, false] {
            let (env, item) = claimed_in_two().await;
            read(&env, |_| {}).await;
            assert!(is_recorded(&env, item).await);
            if is_open_beside {
                read_other(&env, None).await;
            }
            read(&env, |pull| pull.end = merged()).await;
            assert!(!is_done(&env, item).await, "the other half is not in");
            much_happens(&env, item).await;
            read_other(&env, None).await;
            read_other(&env, merged()).await;
            assert!(is_done(&env, item).await, "beside: {is_open_beside}");
        }
    }

    /// More about the item than is read of its log at once.
    async fn much_happens(env: &Env, item: ItemId) {
        let named = EventKind::ReviewEnded(ReviewEnded {
            item,
            member: env.bob.actor.member,
            by: None,
        });
        let mut tx = env.deps.store.begin().await.unwrap();
        for _ in 0..120 {
            let at = env.now();
            tx.append_event(env.project, at, &named).await.unwrap();
        }
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn work_that_spreads_to_another_repository_in_review_is_waited_for() {
        let (env, item) = two_repositories().await;
        claim(&env, item, "bob/refunds").await;
        read(&env, |_| {}).await;
        claim_in(&env, item, "bob/refunds", &["widgets", "api"]).await;
        read(&env, |pull| pull.end = Some(PullEnd::Merged)).await;
        assert!(!is_done(&env, item).await, "nobody proposed the other half");
        read_other(&env, None).await;
        read_other(&env, Some(PullEnd::Merged)).await;
        assert!(is_done(&env, item).await);
    }

    #[tokio::test]
    async fn a_pull_request_set_aside_stays_missing_when_another_repository_gets_its_own() {
        let (env, item) = claimed_in_two().await;
        let second = IssueNumber::new(8).unwrap();
        read(&env, |_| {}).await;
        read(&env, |pull| pull.number = second).await;
        read(&env, |pull| {
            pull.number = second;
            pull.end = Some(PullEnd::Closed);
        })
        .await;
        read_other(&env, None).await;
        read(&env, |pull| pull.end = Some(PullEnd::Merged)).await;
        read_other(&env, Some(PullEnd::Merged)).await;
        assert!(!is_done(&env, item).await, "bob was told so");
    }

    #[tokio::test]
    async fn work_whose_pull_request_was_dropped_is_waited_for_again() {
        let (env, item) = claimed_in_two().await;
        read(&env, |_| {}).await;
        read_other(&env, None).await;
        let dropped = DropPrInput {
            item,
            pr: PrRef::parse("acme/api#3").unwrap(),
        };
        DropPr::new(&env.deps)
            .execute(&env.bob.actor, dropped)
            .await
            .unwrap();
        read(&env, |pull| pull.end = Some(PullEnd::Merged)).await;
        assert!(!is_done(&env, item).await);
    }

    #[tokio::test]
    async fn the_pull_request_of_a_run_says_nothing_of_the_work_in_another_repository() {
        let (env, item) = claimed_in_two().await;
        let review = RunReview {
            item,
            claimed_at: claim_of(&env, item).await.claimed_at,
            pr: PrRef::parse("acme/widgets#7").unwrap(),
        };
        let recorded = RecordRunReview {
            review,
            run: None,
            head: BranchName::parse("bob/refunds").unwrap(),
        };
        StartReview::new(&env.deps)
            .execute_run(&env.bob.actor, recorded)
            .await
            .unwrap();
        read(&env, |pull| pull.end = Some(PullEnd::Merged)).await;
        assert!(!is_done(&env, item).await);
    }

    #[tokio::test]
    async fn work_merged_into_a_branch_that_is_not_protected_is_still_waited_for() {
        let (env, item) = claimed_in_two().await;
        read(&env, |_| {}).await;
        read(&env, |pull| {
            pull.base_ref = "bob/totals".to_owned();
            pull.end = Some(PullEnd::Merged);
        })
        .await;
        read_other(&env, None).await;
        read_other(&env, Some(PullEnd::Merged)).await;
        assert!(!is_done(&env, item).await);
    }

    #[tokio::test]
    async fn a_pull_request_that_is_not_the_holders_own_work_is_recorded_on_no_claim() {
        let others: [fn(&mut ForgePull); 4] = [
            |pull| pull.author = Some(ExternalLogin::parse("dave").unwrap()),
            |pull| pull.author = None,
            |pull| pull.head_ref = "bob/totals".to_owned(),
            |pull| pull.head_repo = Some(TrackerRepo::parse("dave/widgets").unwrap()),
        ];
        for other in others {
            let env = project().await;
            let item = claimed(&env, 1).await;
            read(&env, other).await;
            assert!(!is_recorded(&env, item).await);
        }
    }
}
