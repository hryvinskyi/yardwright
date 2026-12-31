//! The daily retention: what is past its date goes, project by project.

use std::collections::BTreeSet;
use std::sync::Arc;

use time::{Duration, OffsetDateTime};

use yw_domain::commit::CommitSha;
use yw_domain::event::{EventKind, Pruned};
use yw_domain::ids::{ProjectId, ThreadId};
use yw_domain::notify::waited_too_long;
use yw_domain::radar::SHARED_FOR;
use yw_domain::report::ReportDay;
use yw_domain::retention::{Cutoffs, Keeps, PruneCounts, status_outlived, thread_expired};
use yw_domain::tracker::TrackerRepo;

use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, Store};
use crate::records::NotificationState;
use crate::work::Work;

/// Of how many runs the steps are deleted in one transaction, so that no other writer waits long.
const RUNS_AT_ONCE: u32 = 20;

/// How many files sent ahead of their notes are deleted in one transaction, so that no other writer
/// waits long.
const DRAFTS_AT_ONCE: u32 = 10;

/// How many pictures that no words name are deleted in one transaction, so that no other writer waits
/// long: each may hold as much as a file does.
const WORD_PICTURES_AT_ONCE: u32 = 5;

/// How long a notification is kept once it was sent, given up or withdrawn.
pub const NOTIFICATIONS_KEPT: Duration = Duration::days(30);

/// What one pass did.
#[derive(Debug, Default)]
pub struct PruneReport {
    /// What went, per project that lost anything, ordered by project.
    pub pruned: Vec<(ProjectId, PruneCounts)>,
    /// How many browser sessions past their end went, across every project.
    pub ui_sessions: u64,
    /// The projects the pass could not apply, or whose steps of runs, orders for runs, files of notes
    /// never written or pictures of words never said it could not remove, each with why; everything
    /// else was applied all the same.
    pub failed: Vec<(ProjectId, AppError)>,
}

/// Removes, in every project served here and each project in a transaction of its own, the
/// conversations quiet for longer than they are kept — but never one about a work item that is
/// still open, nor one carrying an escalation no arbiter has settled — with their messages, and the
/// events older than the log keeps, with the reports of days before them and what integrations last
/// said of pull requests before them; then records what went in one `pruned` event per project that
/// lost anything. A reader whose cursor is behind what went is told so. The checkouts sessions
/// reported longer ago than a report counts ([`SHARED_FOR`]) go too, without counting in that
/// event: no rule reads them any more. Every notification still waiting to be sent
/// [`yw_domain::notify::NOTIFY_LOOKBACK`] after it was made is withdrawn, its waiting sends with
/// it, whether or not its project has a channel left to send on; and the notifications settled
/// longer ago than [`NOTIFICATIONS_KEPT`] go, with their sends, as do the channels whose
/// confirmation code expired. The writes to the tracker made before the hour
/// each token's writes are counted over go, and so do the commit statuses the forge wrote on
/// commits no open pull request it keeps has as its head; both count in the `pruned` event, and so do the
/// proposals of candidates that closed long ago ([`yw_domain::retention::PROPOSALS_KEPT`]).
/// The steps of managed runs past their date ([`yw_domain::retention::StepsPast`]) go too, with what
/// the pictures of their stories hold, a few runs at a time and without counting in that event: only
/// the run's own member could read the steps, and the story still says that there were pictures. What
/// that member said to the agent goes with the steps, and so do the pictures they added to it. One
/// they added and named in no words goes after a day, as a file sent ahead of a note does.
/// So do the orders members placed for their machines and the listeners on those, past their own
/// date ([`yw_domain::retention::RunOrdersPast`]). The address an invitation was mailed to goes with
/// its time, and the invitation itself once it has been closed for long
/// ([`yw_domain::invitation::Invitation::KEPT`]). None of these moves with a project, so those of
/// one that moved to another server go as well.
/// The files members sent ahead of a note they never wrote go after a day
/// ([`yw_domain::retention::DRAFTS_KEPT`]), without counting in that event: nobody else saw them.
/// Browser sessions past their end go as well. The service runs it once
/// a day; it acts for nobody.
pub struct Prune {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl Prune {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Runs one pass.
    ///
    /// # Errors
    /// [`AppError::Store`] when the projects cannot be listed or the browser sessions cannot be
    /// swept; a project that fails is in the report instead.
    pub async fn execute(&self) -> Result<PruneReport, AppError> {
        let now = self.clock.now();
        let mut tx = self.store.begin().await?;
        let served_here = tx.live_project_ids().await?;
        let every = tx.project_ids().await?;
        let ui_sessions = tx.delete_expired_ui_sessions(now).await?;
        tx.commit().await?;
        let mut report = PruneReport {
            ui_sessions,
            ..PruneReport::default()
        };
        let cutoffs = Cutoffs::at(now);
        for project in served_here {
            match self.prune_drafts(project, &cutoffs).await {
                Ok(()) => {}
                Err(error) if error.takes_no_changes() => {
                    tracing::debug!(%project, "the project takes no changes, so the files of its unwritten notes stay");
                }
                Err(error) => report.failed.push((project, error)),
            }
            match self.prune(project, &cutoffs).await {
                Ok(counts) => {
                    if !counts.is_empty() {
                        report.pruned.push((project, counts));
                    }
                }
                Err(error) if error.takes_no_changes() => {
                    tracing::debug!(%project, "the project takes no changes, so what is past its date stays");
                }
                Err(error) => report.failed.push((project, error)),
            }
        }
        for project in every {
            let steps = self.prune_run_steps(project, &cutoffs).await;
            let orders = self.prune_run_orders(project, &cutoffs).await;
            let pictures = self.prune_word_pictures(project, &cutoffs).await;
            let invitations = self.prune_invitations(project).await;
            if let Err(error) = steps.and(orders).and(pictures).and(invitations) {
                report.failed.push((project, error));
            }
        }
        Ok(report)
    }

    async fn prune_run_steps(&self, project: ProjectId, cutoffs: &Cutoffs) -> Result<(), AppError> {
        loop {
            let mut work = Work::begin_unattended(&*self.store, project).await?;
            let runs = work
                .delete_old_run_steps(project, &cutoffs.run_steps, RUNS_AT_ONCE)
                .await?;
            work.commit_despite_move().await?;
            if runs < u64::from(RUNS_AT_ONCE) {
                return Ok(());
            }
        }
    }

    async fn prune_drafts(&self, project: ProjectId, cutoffs: &Cutoffs) -> Result<(), AppError> {
        loop {
            let mut work = Work::begin_unattended(&*self.store, project).await?;
            let files = work
                .delete_old_drafts(project, cutoffs.drafts, DRAFTS_AT_ONCE)
                .await?;
            work.commit_quietly().await?;
            if files < u64::from(DRAFTS_AT_ONCE) {
                return Ok(());
            }
        }
    }

    async fn prune_word_pictures(
        &self,
        project: ProjectId,
        cutoffs: &Cutoffs,
    ) -> Result<(), AppError> {
        loop {
            let mut work = Work::begin_unattended(&*self.store, project).await?;
            let pictures = work
                .delete_old_word_pictures(project, cutoffs.drafts, WORD_PICTURES_AT_ONCE)
                .await?;
            work.commit_despite_move().await?;
            if pictures < u64::from(WORD_PICTURES_AT_ONCE) {
                return Ok(());
            }
        }
    }

    async fn prune_run_orders(
        &self,
        project: ProjectId,
        cutoffs: &Cutoffs,
    ) -> Result<(), AppError> {
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        work.delete_old_run_orders(project, &cutoffs.run_orders)
            .await?;
        work.commit_despite_move().await
    }

    async fn prune_invitations(&self, project: ProjectId) -> Result<(), AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        work.clear_old_invitations(project, now).await?;
        work.commit_despite_move().await
    }

    async fn prune(&self, project: ProjectId, cutoffs: &Cutoffs) -> Result<PruneCounts, AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        let mut counts = PruneCounts::default();
        let escalated: BTreeSet<ThreadId> = work
            .open_escalations(project)
            .await?
            .into_iter()
            .map(|open| open.thread)
            .collect();
        for quiet in work.quiet_threads(project, cutoffs.threads).await? {
            let open_item = match quiet.item {
                Some(item) => work
                    .item(project, item)
                    .await?
                    .is_some_and(|item| !item.is_closed()),
                None => false,
            };
            let keeps = Keeps {
                open_item,
                open_escalation: escalated.contains(&quiet.thread),
            };
            if thread_expired(quiet.last_activity, keeps, cutoffs) {
                counts.messages += work.delete_thread(project, quiet.thread).await?;
                counts.threads += 1;
            }
        }
        counts.events = work
            .delete_events_before(project, cutoffs.events)
            .await?
            .count;
        counts.tracker_writes = work
            .prune_tracker_writes(project, cutoffs.tracker_writes)
            .await?;
        counts.forge_statuses = outlived_statuses(&mut work, project).await?;
        counts.proposals = work
            .delete_old_proposals(project, cutoffs.proposals)
            .await?;
        work.delete_hook_reports_before(project, ReportDay::of(cutoffs.events))
            .await?;
        work.delete_pr_states_before(project, cutoffs.events)
            .await?;
        work.delete_session_checkouts_before(project, now - SHARED_FOR)
            .await?;
        for waiting in work.pending_notifications(project).await? {
            if waited_too_long(waiting.created_at, now) {
                work.set_notification_state(
                    project,
                    waiting.id,
                    NotificationState::Withdrawn { at: now },
                )
                .await?;
            }
        }
        work.delete_settled_notifications_before(project, now - NOTIFICATIONS_KEPT)
            .await?;
        work.delete_expired_pending_channels(project, now).await?;
        if !counts.is_empty() {
            work.record(now, EventKind::Pruned(Pruned { counts }))
                .await?;
        }
        work.commit(&*self.notifier).await?;
        Ok(counts)
    }
}

/// Forgets every commit status the forge wrote on a commit that no open pull request of its
/// repository, as the forge keeps them, has as its head; how many went.
async fn outlived_statuses(work: &mut Work, project: ProjectId) -> Result<u64, AppError> {
    let commits: BTreeSet<(TrackerRepo, CommitSha)> = work
        .forge_statuses_since(project, OffsetDateTime::UNIX_EPOCH)
        .await?
        .into_iter()
        .map(|written| (written.repo, written.sha))
        .collect();
    let repos: BTreeSet<&TrackerRepo> = commits.iter().map(|(repo, _)| repo).collect();
    let mut open_heads = BTreeSet::new();
    for repo in repos {
        for seen in work.open_forge_pulls(project, repo).await? {
            open_heads.insert((seen.pull.repo, seen.pull.head_sha));
        }
    }
    let mut forgotten = 0;
    for (repo, sha) in &commits {
        if status_outlived(repo, sha, &open_heads) {
            forgotten += work.forget_forge_statuses_on(project, repo, sha).await?;
        }
    }
    Ok(forgotten)
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use yw_domain::handle::Handle;
    use yw_domain::ids::{EventId, ItemId, ProposalId, SessionId, ThreadId};
    use yw_domain::member::PersonRole;
    use yw_domain::message::{Body, Importance, SessionLabel, Subject};
    use yw_domain::notify::MailAddress;
    use yw_domain::proposal::{Closing, Proposal, ProposalEnd, ProposalState};

    use super::*;
    use crate::fakes::FakeMailer;
    use crate::public_url::PublicUrl;
    use crate::use_cases::testing::proposals::candidate;
    use crate::use_cases::testing::{Env, Person};
    use crate::use_cases::{
        Addressees, ClaimItem, ClaimItemInput, Complete, EventCursor, Invitations, InviteInput,
        ListEvents, ListThreads, PostMessage, PostMessageInput, StartThread, StartThreadInput,
    };

    async fn thread(env: &Env, subject: &str, item: Option<ItemId>) -> ThreadId {
        StartThread::new(&env.deps)
            .execute(
                &env.alice.actor,
                StartThreadInput {
                    subject: Subject::parse(subject).unwrap(),
                    to: Addressees::Members(vec![Handle::parse("bob").unwrap()]),
                    item,
                    label: SessionLabel::parse("laptop/4f2a91c0").unwrap(),
                    body: Body::parse("hello").unwrap(),
                    importance: Importance::Normal,
                    ack_required: false,
                },
            )
            .await
            .unwrap()
            .thread
            .record
            .id
    }

    async fn reply(env: &Env, thread: ThreadId) {
        PostMessage::new(&env.deps)
            .execute(
                &env.bob.actor,
                PostMessageInput {
                    thread,
                    label: SessionLabel::parse("desktop/77aa01bc").unwrap(),
                    body: Body::parse("still here").unwrap(),
                    importance: Importance::Normal,
                    ack_required: false,
                },
            )
            .await
            .unwrap();
    }

    async fn claim(env: &Env, who: &Person, item: ItemId) {
        ClaimItem::new(&env.deps)
            .execute(
                &who.actor,
                ClaimItemInput {
                    branches: Default::default(),
                    item,
                    session: who.session,
                    areas: Vec::new(),
                    wide: None,
                    kind: None,
                },
            )
            .await
            .unwrap();
    }

    async fn subjects(env: &Env) -> Vec<String> {
        let mut found: Vec<String> = ListThreads::new(&env.deps)
            .execute(&env.alice.actor, None)
            .await
            .unwrap()
            .into_iter()
            .map(|summary| summary.thread.record.subject.to_string())
            .collect();
        found.sort();
        found
    }

    /// The commit status `context` with `state`, written on `sha` of `acme/widgets` now.
    fn status_on(
        env: &Env,
        sha: &str,
        context: &str,
        state: yw_domain::pr_status::PrState,
    ) -> crate::ports::WrittenStatus {
        crate::ports::WrittenStatus {
            repo: widgets(),
            sha: yw_domain::commit::CommitSha::parse(sha).unwrap(),
            status: yw_domain::tracker::CommitStatus {
                state,
                description: "said".to_owned(),
                context: yw_domain::pr_status::StatusContext::parse(context).unwrap(),
            },
            written_at: env.now(),
        }
    }

    fn widgets() -> yw_domain::tracker::TrackerRepo {
        yw_domain::tracker::TrackerRepo::parse("acme/widgets").unwrap()
    }

    /// Keeps what the forge wrote and read: a write under alice's token, now; an open pull
    /// request whose head is `aaaa1111`, with a status on it; and two statuses on `bbbb2222`, a
    /// commit no open pull request has as its head.
    async fn forge_wrote(env: &Env) {
        use yw_domain::pr_status::PrState;

        let mut tx = env.deps.store.begin().await.unwrap();
        tx.record_tracker_write(env.project, env.alice.actor.member, env.now())
            .await
            .unwrap();
        let open = crate::ports::SeenPull {
            pull: crate::ports::ForgePull {
                repo: widgets(),
                number: yw_domain::tracker::IssueNumber::new(4).unwrap(),
                title: None,
                end: None,
                draft: false,
                merged_at: None,
                updated_at: env.now(),
                author: None,
                head_ref: "bob/4".to_owned(),
                head_repo: Some(widgets()),
                head_sha: yw_domain::commit::CommitSha::parse("aaaa1111").unwrap(),
                base_ref: "main".to_owned(),
            },
            etag: None,
            reported: None,
            mergeable_told: None,
            recorded: false,
        };
        tx.put_forge_pull(env.project, &open).await.unwrap();
        for written in [
            status_on(env, "aaaa1111", "dibs", PrState::Failure),
            status_on(env, "bbbb2222", "dibs", PrState::Failure),
            status_on(env, "bbbb2222", "deploy", PrState::Success),
        ] {
            tx.put_forge_status(env.project, &written).await.unwrap();
        }
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn the_address_an_invitation_went_to_goes_with_its_time_and_the_invitation_a_month_later()
    {
        let env = Env::new().await;
        let deps = Dependencies {
            mailer: Some(Arc::new(FakeMailer::default())),
            public_url: Some(PublicUrl::parse("https://yw.example.com").unwrap()),
            ..env.deps.clone()
        };
        let input = InviteInput {
            role: PersonRole::Member,
            mail_to: Some(MailAddress::parse("carol@example.com").unwrap()),
        };
        let invitations = Invitations::new(&deps);
        invitations.make(&env.alice.actor, input).await.unwrap();
        let left = async |after: Duration| {
            env.advance(after);
            let report = Prune::new(&deps).execute().await.unwrap();
            assert!(report.failed.is_empty(), "{report:?}");
            let mut tx = env.deps.store.read().await.unwrap();
            let left = tx.invitations(env.project).await.unwrap();
            let addresses = left
                .iter()
                .map(|one| one.mailed.as_ref().unwrap().to.clone());
            addresses.map(|to| to.is_some()).collect::<Vec<bool>>()
        };
        assert_eq!(left(Duration::days(6)).await, [true]);
        env.move_away(None).await;
        assert_eq!(left(Duration::days(1)).await, [false], "it moved since");
        assert_eq!(left(Duration::days(31)).await, Vec::<bool>::new());
    }

    #[tokio::test]
    async fn a_proposal_goes_half_a_year_after_it_closed_and_is_counted() {
        let env = Env::new().await;
        let alice = env.alice.actor.member;
        let mut proposal = Proposal::new(ProposalId(1), candidate('1'), alice, env.now()).unwrap();
        proposal.state = ProposalState::Closed(Closing {
            by: alice,
            at: env.now(),
            approval: None,
            taken: None,
            end: ProposalEnd::Withdrawn { why: None },
        });
        let mut tx = env.deps.store.begin().await.unwrap();
        tx.insert_proposal(env.project, &proposal).await.unwrap();
        tx.commit().await.unwrap();

        env.advance(Duration::days(180));
        for (later, expected) in [(Duration::ZERO, 0), (Duration::SECOND, 1)] {
            env.advance(later);
            let report = Prune::new(&env.deps).execute().await.unwrap();
            let gone = report.pruned.iter().map(|(_, counts)| counts.proposals);
            assert_eq!(gone.sum::<u64>(), expected, "{report:?}");
        }
    }

    #[tokio::test]
    async fn quiet_threads_and_old_events_go_by_date_but_an_open_items_thread_stays() {
        let env = Env::new().await;
        forge_wrote(&env).await;
        let open = env.item("gh:acme/widgets#1").await;
        let done = env.item("gh:acme/widgets#2").await;
        claim(&env, &env.alice, open).await;
        claim(&env, &env.bob, done).await;
        Complete::new(&env.deps)
            .execute(&env.bob.actor, done)
            .await
            .unwrap();
        thread(&env, "Quiet", None).await;
        thread(&env, "About the open item", Some(open)).await;
        thread(&env, "About the done item", Some(done)).await;
        let lively = thread(&env, "Lively", None).await;
        let old_cursor = env.events().await.last().unwrap().id;
        env.advance(Duration::days(100));
        reply(&env, lively).await;
        env.advance(Duration::days(81));
        let mut tx = env.deps.store.begin().await.unwrap();
        tx.record_tracker_write(env.project, env.alice.actor.member, env.now())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let report = Prune::new(&env.deps).execute().await.unwrap();
        assert!(report.failed.is_empty());
        assert_eq!(report.pruned.len(), 1);
        let (project, counts) = report.pruned[0];
        assert_eq!(project, env.project);
        assert_eq!(
            (counts.threads, counts.messages),
            (2, 2),
            "the quiet thread and the done item's, a message each"
        );
        assert!(counts.events > 0);
        assert_eq!(
            (counts.tracker_writes, counts.forge_statuses),
            (1, 2),
            "the write made before the hour the ledger counts, and both statuses on a commit no \
             open pull request has as its head"
        );
        let mut tx = env.deps.store.begin().await.unwrap();
        assert_eq!(
            tx.tracker_writes_since(
                env.project,
                env.alice.actor.member,
                crate::use_cases::testing::START
            )
            .await
            .unwrap(),
            1,
            "the write within the hour stays"
        );
        let on = |sha: &str| yw_domain::commit::CommitSha::parse(sha).unwrap();
        assert_eq!(
            tx.forge_statuses_on(env.project, &widgets(), &on("aaaa1111"))
                .await
                .unwrap()
                .len(),
            1,
            "the status on an open pull request's head stays"
        );
        drop(tx);
        assert_eq!(
            subjects(&env).await,
            ["About the open item", "Lively"],
            "180 days after the last message, unless the item is open"
        );
        let kinds = env.kinds_after(0).await;
        assert!(
            kinds
                .iter()
                .all(|kind| !matches!(kind, EventKind::ThreadStarted(_))),
            "every thread was started before the log's date"
        );
        assert_eq!(kinds.last(), Some(&EventKind::Pruned(Pruned { counts })));
        assert!(
            kinds
                .iter()
                .any(|kind| matches!(kind, EventKind::MessagePosted(_))),
            "the reply 81 days ago is younger than the log keeps"
        );

        let again = Prune::new(&env.deps).execute().await.unwrap();
        assert!(again.pruned.is_empty(), "nothing more is past its date");
        assert_eq!(env.kinds_after(0).await, kinds, "and no event says so");

        let list = ListEvents::new(&env.deps);
        let behind = list
            .execute(
                &env.alice.actor,
                EventCursor::After(EventId(old_cursor.0 - 1)),
                10,
            )
            .await
            .unwrap_err();
        assert_eq!(behind.code(), "cursor_expired");
        assert!(
            list.execute(&env.alice.actor, EventCursor::After(old_cursor), 10)
                .await
                .is_ok(),
            "a reader that had every event removed missed nothing"
        );
        assert!(
            list.execute(&env.alice.actor, EventCursor::Start, 10)
                .await
                .is_ok(),
            "a reader starts again from the oldest kept"
        );
        let newest = env.events().await.last().unwrap().id;
        assert!(
            list.execute(&env.alice.actor, EventCursor::After(newest), 10)
                .await
                .is_ok()
        );
        assert!(
            list.execute(
                &env.alice.actor,
                EventCursor::After(EventId(newest.0 + 5)),
                10
            )
            .await
            .is_ok()
        );
    }

    #[tokio::test]
    async fn a_thread_stays_while_its_item_is_open_and_goes_once_the_item_is_done() {
        let env = Env::new().await;
        let item = env.item("gh:acme/widgets#7").await;
        claim(&env, &env.alice, item).await;
        thread(&env, "Long work", Some(item)).await;
        env.advance(Duration::days(400));
        Prune::new(&env.deps).execute().await.unwrap();
        assert_eq!(subjects(&env).await, ["Long work"]);
        Complete::new(&env.deps)
            .execute(&env.alice.actor, item)
            .await
            .unwrap();
        Prune::new(&env.deps).execute().await.unwrap();
        assert!(subjects(&env).await.is_empty());
    }

    #[tokio::test]
    async fn a_thread_with_an_escalation_still_waiting_stays_until_an_arbiter_settles_it() {
        use yw_domain::escalation::{EscalationReason, EscalationSubject};
        use yw_domain::slot::SlotName;

        use crate::use_cases::{AckMessage, Escalate, EscalateInput};

        let env = Env::with_settings(
            r#"{"arbiters": ["alice"], "slots": [{"name": "deploy:prod", "max_hold": "30m"}]}"#,
        )
        .await;
        let sent = Escalate::new(&env.deps)
            .execute(
                &env.bob.actor,
                EscalateInput {
                    subject: EscalationSubject::Slot(SlotName::parse("deploy:prod").unwrap()),
                    reason: EscalationReason::parse("who deploys first?").unwrap(),
                },
            )
            .await
            .unwrap();
        env.advance(Duration::days(200));
        Prune::new(&env.deps).execute().await.unwrap();
        assert_eq!(
            subjects(&env).await,
            ["Escalated by bob: the slot deploy:prod"],
            "no item keeps it, the escalation does"
        );
        AckMessage::new(&env.deps)
            .execute(&env.alice.actor, sent.message)
            .await
            .unwrap();
        env.advance(Duration::days(181));
        Prune::new(&env.deps).execute().await.unwrap();
        assert!(subjects(&env).await.is_empty(), "settled, it goes by date");
    }

    #[tokio::test]
    async fn a_checkout_reported_longer_ago_than_an_hour_goes_and_one_within_the_hour_stays() {
        use crate::use_cases::Heartbeat;
        use crate::use_cases::testing::{in_checkout, session};

        let env = Env::new().await;
        let other = session(&env.deps, &env.bob.actor, "desktop", "desktop/second").await;
        let heartbeat = Heartbeat::new(&env.deps);
        heartbeat
            .execute(
                &env.bob.actor,
                env.bob.session,
                Some(&in_checkout('a', None)),
            )
            .await
            .unwrap();
        env.advance(Duration::minutes(2));
        heartbeat
            .execute(&env.bob.actor, other, Some(&in_checkout('b', None)))
            .await
            .unwrap();
        env.advance(Duration::minutes(59));
        let before = env.events().await.len();
        let report = Prune::new(&env.deps).execute().await.unwrap();
        assert!(report.failed.is_empty());
        assert!(report.pruned.is_empty(), "no pruned event counts them");
        assert_eq!(env.events().await.len(), before);
        let mut tx = env.deps.store.begin().await.unwrap();
        let kept = tx
            .session_checkouts(
                env.project,
                env.bob.actor.member,
                crate::use_cases::testing::START,
            )
            .await
            .unwrap();
        let kept: Vec<(SessionId, String)> = kept
            .into_iter()
            .map(|reported| (reported.session, reported.checkout.to_string()))
            .collect();
        assert_eq!(
            kept,
            [(other, "b".repeat(32))],
            "a report counts for an hour: the one 59 minutes old stays, the one 61 minutes old went"
        );
    }

    /// Stores settings for the project that name a hot-file rule kind this build does not know,
    /// as a rollback to an older build leaves them.
    async fn store_settings_that_do_not_parse(env: &Env) {
        let unknown = r#"{"hot": [{"paths": ["**/*.lock"], "kind": "rebuild-on-merge"}]}"#;
        let mut tx = env.deps.store.begin().await.unwrap();
        tx.put_settings(env.project, &crate::use_cases::testing::document(unknown))
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn settings_that_do_not_parse_change_nothing_the_retention_removes() {
        use crate::use_cases::Heartbeat;
        use crate::use_cases::testing::in_checkout;

        let env = Env::new().await;
        Heartbeat::new(&env.deps)
            .execute(
                &env.bob.actor,
                env.bob.session,
                Some(&in_checkout('a', None)),
            )
            .await
            .unwrap();
        env.advance(Duration::days(100));
        store_settings_that_do_not_parse(&env).await;

        let report = Prune::new(&env.deps).execute().await.unwrap();
        assert!(
            report.failed.is_empty(),
            "the retention ran: {:?}",
            report.failed
        );
        assert_eq!(report.pruned.len(), 1, "the retention was applied");
        let (project, counts) = report.pruned[0];
        assert_eq!(project, env.project);
        assert!(counts.events > 0);
        let kinds = env.kinds_after(0).await;
        assert_eq!(kinds, [EventKind::Pruned(Pruned { counts })]);
        let mut tx = env.deps.store.begin().await.unwrap();
        let kept = tx
            .session_checkouts(
                env.project,
                env.bob.actor.member,
                crate::use_cases::testing::START,
            )
            .await
            .unwrap();
        assert!(
            kept.is_empty(),
            "a report counts for an hour whatever the stored settings say"
        );
    }

    #[tokio::test]
    async fn reports_and_pull_request_states_go_with_the_events_of_their_days() {
        use yw_domain::report::{DayCounts, DayReport, HeartbeatReports, Tally};
        use yw_domain::review::PrRef;

        use crate::use_cases::{Heartbeat, PrStateReport, ReportPrState};

        let env = Env::new().await;
        env.advance(Duration::days(1));
        let first = ReportDay::of(env.now());
        let reports = HeartbeatReports::new(
            yw_domain::report::MachineId::from_bits(1),
            vec![DayReport {
                day: first,
                counts: DayCounts::new([(Tally::Unreachable, 1)].into_iter().collect(), Vec::new())
                    .unwrap(),
            }],
        )
        .unwrap();
        Heartbeat::new(&env.deps)
            .execute_reporting(&env.bob.actor, env.bob.session, None, Some(&reports), None)
            .await
            .unwrap();
        let pr = PrRef::parse("acme/widgets#3").unwrap();
        ReportPrState::new(&env.deps)
            .execute(
                &env.importer,
                PrStateReport {
                    pr: pr.clone(),
                    mergeable: false,
                    head: None,
                },
            )
            .await
            .unwrap();
        env.advance(Duration::days(91));
        Prune::new(&env.deps).execute().await.unwrap();
        let mut tx = env.deps.store.begin().await.unwrap();
        assert!(
            tx.hook_reports(env.project, first, ReportDay::of(env.now()))
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(tx.pr_mergeable(env.project, &pr).await.unwrap(), None);
    }
}
