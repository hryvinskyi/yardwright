//! The worker that makes yw's writes to the outside tracker: one pass over a project, as the
//! service runs it on a schedule for every project served here that names a tracker.
//!
//! A pass holds its project for itself, so no two run at once; a hold left by a pass that
//! stopped runs out and the next pass takes it. It first puts back what a stopped run left half
//! made: a write marked running, and an intent of a member's request older than any request
//! waits. Then it takes the actions that may run — queued or unknown, their wait over, nothing on
//! their item holding them back — the openings nobody knows the fate of first, then one action of
//! each token in turn, no more than a pass takes.
//!
//! Each action is written under its author's token, or the reader's when nobody's change filed
//! it. One whose author has no token yw can use waits for one, spending no attempt, and one nobody
//! knew had landed or not is still found out once it runs again. A token the
//! tracker paused, one short of query points and one that made its writes for the hour are left
//! for a later pass, and two actions under one token are spaced apart. Before each action the pass
//! looks whether its token is still the one its member stores; once it was deleted or replaced,
//! the rest of the actions under it are left for the next pass. An action that waits for a token
//! its author has by now, stored while the action's call was being refused, goes back in the queue.
//!
//! An action is marked running in a short transaction, its call made outside any transaction,
//! and its outcome recorded in a second one, each guarded by the version the action was read at.
//! A write that landed is done and recorded in its token's ledger; one the tracker refused is
//! blocked with its reason; a limit pauses the token and puts the action back where it started,
//! spending no attempt; a passing fault spends an attempt and waits longer each time, until the
//! action fails; and a write whose answer never came is found out before it is made again. A
//! token the tracker refused is marked so only while it is still the one its member stores.

mod calls;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use time::{Duration, OffsetDateTime};

use yw_domain::event::{EventKind, ItemPublished};
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{ActionId, MemberId, ProjectId};
use yw_domain::item::ItemState;
use yw_domain::member::ExternalLogin;
use yw_domain::settings::TrackerSettings;
use yw_domain::tracker::{
    Action, ActionKind, ActionState, LEDGER_WINDOW, MOST_ACTIONS_A_PASS, PASS_HOLD, TokenAllowance,
    TrackerPass, WRITE_SPACING, Waiting, WrittenRow, blockers, take_turns, writes_left,
};

use self::calls::{CallFor, Landed, call_of};
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::outbox;
use crate::ports::{
    Clock, EventNotifier, Pacer, Read, Store, StoreError, Tracker, TrackerCredentials,
    TrackerError, UsableToken,
};
use crate::publishing::from_credentials;
use crate::work::Work;

/// How long a member's request waits at most for the tracker; an intent older than this was left
/// by a request that stopped.
const HELD_LONGEST: Duration = Duration::minutes(1);

/// Why a write is missed whose answer never came.
const NO_ANSWER: &str = "the tracker did not answer in time";

/// What one pass over every project served here did.
#[derive(Debug, Default)]
pub struct WorkerReport {
    /// How many projects that name a tracker were passed over.
    pub projects: usize,
    /// How many actions ran to an outcome.
    pub ran: usize,
    /// The projects the pass failed in, each with why; the others were passed over all the same.
    pub failed: Vec<(ProjectId, AppError)>,
}

/// Makes the writes the outbox holds, as the module says.
pub struct TrackerWorker {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
    credentials: Arc<dyn TrackerCredentials>,
    tracker: Option<Arc<dyn Tracker>>,
    pacer: Arc<dyn Pacer>,
    notifier: Arc<dyn EventNotifier>,
}

/// A token a pass writes under, and what the pass knows of it.
struct TokenState {
    /// The token, when yw has one it can use, with which stored token it is.
    token: Option<UsableToken>,
    /// The login it signs in as.
    login: Option<ExternalLogin>,
    /// What the tracker last said is left of its allowance.
    allowance: TokenAllowance,
    /// Its writes in the last hour, this pass's included.
    writes: u64,
    /// When this pass last wrote under it.
    last_write: Option<OffsetDateTime>,
    /// Whether the pass leaves its actions for a later one.
    resting: bool,
}

impl TokenState {
    /// Whether the token writes nothing more this pass, as things stand at `now`.
    fn spent(&self, now: OffsetDateTime) -> bool {
        self.resting
            || self.token.is_none()
            || self.allowance.paused_at(now).is_some()
            || self.allowance.graphql_low(now)
            || writes_left(self.writes) == 0
    }
}

/// An action the pass takes, and the member whose token runs its call.
struct Taken {
    /// The action as the pass read it.
    action: Action,
    /// The member whose token runs its call.
    runner: MemberId,
    /// Whether that token only looks for an earlier write, its author having none to write with.
    finding_only: bool,
    /// The login the action is written under: its author's, or the runner's when it has none.
    login: Option<ExternalLogin>,
}

/// An action marked running, with what its call needs.
struct Started {
    /// The action, running.
    action: Action,
    /// The state it was started from.
    from: ActionState,
    /// Its item, when it writes on an item's issue.
    item: Option<ItemState>,
}

impl TrackerWorker {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
            credentials: deps.credentials(),
            tracker: deps.tracker.clone(),
            pacer: deps.pacer.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Passes over every project served here that names a tracker once. A server that cannot write
    /// to the tracker passes over none.
    ///
    /// # Errors
    /// [`AppError::Store`] when the projects cannot be listed; a project the pass fails in is in
    /// the report instead.
    pub async fn execute(&self) -> Result<WorkerReport, AppError> {
        let mut report = WorkerReport::default();
        let Some(tracker) = self.tracker.clone() else {
            return Ok(report);
        };
        let mut tx = self.store.read().await?;
        let projects = tx.live_project_ids().await?;
        drop(tx);
        for project in projects {
            match self.pass(project, &*tracker).await {
                Ok(Some(ran)) => {
                    report.projects += 1;
                    report.ran += ran;
                }
                Ok(None) => {}
                Err(error) if error.takes_no_changes() => {}
                Err(error) => report.failed.push((project, error)),
            }
        }
        Ok(report)
    }

    /// One pass over `project`, holding it; `None` when it names no tracker or another pass holds
    /// it, else how many actions ran to an outcome.
    async fn pass(
        &self,
        project: ProjectId,
        tracker: &dyn Tracker,
    ) -> Result<Option<usize>, AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        let settings = work.project_settings(&self.hot_rules).await?;
        let Some(settings) = settings.tracker().cloned() else {
            work.commit_quietly().await?;
            return Ok(None);
        };
        let held = work
            .take_tracker_lease(project, TrackerPass::Worker, now, now + PASS_HOLD)
            .await?;
        if !held {
            work.commit_quietly().await?;
            return Ok(None);
        }
        put_back(&mut work, project, now).await?;
        work.commit_quietly().await?;
        let ran = self.run_due(project, tracker, &settings).await;
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        work.end_tracker_pass(project, TrackerPass::Worker, self.clock.now(), None, &[])
            .await?;
        work.commit_quietly().await?;
        ran.map(Some)
    }

    /// Puts back the actions whose wait for a token is over, then takes the project's actions that
    /// may run, and runs them.
    async fn run_due(
        &self,
        project: ProjectId,
        tracker: &dyn Tracker,
        settings: &TrackerSettings,
    ) -> Result<usize, AppError> {
        self.requeue_with_a_token(project).await?;
        self.run(project, tracker, settings).await
    }

    /// Puts back in the queue the actions that wait for a token their author stores by now.
    async fn requeue_with_a_token(&self, project: ProjectId) -> Result<(), AppError> {
        let unfinished = {
            let mut read = self.store.read().await?;
            read.unfinished_tracker_actions(project).await?
        };
        let authors: BTreeSet<MemberId> = unfinished
            .iter()
            .filter(|action| action.state == ActionState::WaitingForToken)
            .filter_map(|action| action.author)
            .collect();
        for author in authors {
            let stored = self
                .credentials
                .usable_token(project, author)
                .await
                .map_err(from_credentials)?;
            if stored.is_none() {
                continue;
            }
            let mut work = Work::begin_unattended(&*self.store, project).await?;
            outbox::requeue_waiting(&mut *work, project, author, self.clock.now()).await?;
            work.commit_quietly().await?;
        }
        Ok(())
    }

    /// Takes the project's actions that may run, and runs them.
    async fn run(
        &self,
        project: ProjectId,
        tracker: &dyn Tracker,
        settings: &TrackerSettings,
    ) -> Result<usize, AppError> {
        let now = self.clock.now();
        let mut read = self.store.read().await?;
        let unfinished = read.unfinished_tracker_actions(project).await?;
        let reader = read
            .member_by_handle(project, settings.reader())
            .await?
            .filter(|member| member.is_present())
            .map(|member| member.id);
        drop(read);
        let due: Vec<&Action> = unfinished
            .iter()
            .filter(|action| {
                matches!(action.state, ActionState::Queued | ActionState::Unknown)
                    && action.not_before.is_none_or(|at| at <= now)
                    && blockers(action, &unfinished).is_empty()
            })
            .collect();
        let mut tokens: BTreeMap<MemberId, TokenState> = BTreeMap::new();
        for member in due
            .iter()
            .filter_map(|action| action.author)
            .chain(reader)
            .collect::<BTreeSet<_>>()
        {
            tokens.insert(member, self.token_state(project, member, now).await?);
        }
        let usable = |member: MemberId, tokens: &BTreeMap<MemberId, TokenState>| {
            tokens
                .get(&member)
                .is_some_and(|state| state.token.is_some())
        };
        let mut taken: BTreeMap<ActionId, Taken> = BTreeMap::new();
        let mut waiting = Vec::new();
        let mut tokenless = Vec::new();
        for action in due {
            let runner = match action.author {
                Some(author) if usable(author, &tokens) => Some((author, false)),
                Some(_)
                    if action.payload.kind() == ActionKind::CreateIssue && action.is_in_doubt() =>
                {
                    reader
                        .filter(|reader| usable(*reader, &tokens))
                        .map(|reader| (reader, true))
                }
                Some(_) => None,
                None => reader
                    .filter(|reader| usable(*reader, &tokens))
                    .map(|r| (r, false)),
            };
            let Some((runner, finding_only)) = runner else {
                if action.author.is_some() {
                    tokenless.push(action.clone());
                }
                continue;
            };
            if tokens.get(&runner).is_some_and(|state| state.spent(now)) {
                continue;
            }
            waiting.push(Waiting {
                action: action.id,
                token: runner,
                first: action.payload.kind() == ActionKind::CreateIssue && action.is_in_doubt(),
            });
            taken.insert(
                action.id,
                Taken {
                    action: action.clone(),
                    runner,
                    finding_only,
                    login: tokens
                        .get(&action.author.unwrap_or(runner))
                        .and_then(|state| state.login.clone()),
                },
            );
        }
        for action in tokenless {
            self.wait_for_token(project, &action).await?;
        }
        let mut ran = 0;
        for id in take_turns(&waiting, MOST_ACTIONS_A_PASS) {
            let Some(next) = taken.remove(&id) else {
                continue;
            };
            let Some(state) = tokens.get_mut(&next.runner) else {
                continue;
            };
            if state.spent(self.clock.now()) {
                continue;
            }
            if self
                .run_one(project, tracker, settings, &next, state)
                .await?
            {
                ran += 1;
            }
        }
        Ok(ran)
    }

    /// What the pass knows of `member`'s token at `now`.
    async fn token_state(
        &self,
        project: ProjectId,
        member: MemberId,
        now: OffsetDateTime,
    ) -> Result<TokenState, AppError> {
        let token = self
            .credentials
            .usable_token(project, member)
            .await
            .map_err(from_credentials)?;
        let login = self
            .credentials
            .login_of(project, member)
            .await
            .map_err(from_credentials)?;
        let mut read = self.store.read().await?;
        let allowance = read
            .tracker_allowance(project, member)
            .await?
            .unwrap_or_else(|| TokenAllowance::fresh(member));
        let writes = read
            .tracker_writes_since(project, member, now - LEDGER_WINDOW)
            .await?;
        Ok(TokenState {
            token,
            login,
            allowance,
            writes,
            last_write: None,
            resting: false,
        })
    }

    /// Moves `action`, whose author has no token yw can use, to wait for one, spending no attempt.
    async fn wait_for_token(&self, project: ProjectId, action: &Action) -> Result<(), AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        let Some(stored) = work.tracker_action(project, action.id).await? else {
            return Ok(());
        };
        if stored.version != action.version {
            return Ok(());
        }
        let mut waiting = stored.clone();
        let from = waiting.start(now).map_err(corrupt)?;
        waiting.wait_for_token(now, from).map_err(corrupt)?;
        if work
            .update_tracker_action(project, &waiting, stored.version)
            .await?
        {
            work.commit_quietly().await?;
        }
        Ok(())
    }

    /// Runs one action under its runner's token, `state`: marks it running, makes its call and
    /// records the outcome. Answers whether it ran to an outcome; an action changed since the
    /// pass read it is left alone, and so is every one left once the token is no longer the one its
    /// member stores.
    async fn run_one(
        &self,
        project: ProjectId,
        tracker: &dyn Tracker,
        settings: &TrackerSettings,
        taken: &Taken,
        state: &mut TokenState,
    ) -> Result<bool, AppError> {
        let Some(UsableToken { token, stamp }) = state.token.clone() else {
            return Ok(false);
        };
        if let Some(last) = state.last_write {
            let waited = self.clock.now() - last;
            if waited < WRITE_SPACING {
                self.pacer.wait(WRITE_SPACING - waited).await;
            }
        }
        if !self
            .credentials
            .is_still_usable(project, taken.runner, &stamp)
            .await
            .map_err(from_credentials)?
        {
            state.resting = true;
            return Ok(false);
        }
        let Some(started) = self.start(project, &taken.action).await? else {
            return Ok(false);
        };
        state.last_write = Some(self.clock.now());
        let call = CallFor {
            tracker,
            writer: (!taken.finding_only).then_some(&token),
            finder: &token,
            login: taken.login.as_ref(),
            action: &started.action,
            from: started.from,
            item: started.item.as_ref(),
            settings,
        };
        let outcome = call_of(started.action.payload.kind()).make(&call).await;
        self.record(project, taken.runner, &started, &outcome, state)
            .await?;
        Ok(true)
    }

    /// Marks the action running, when it is as the pass read it; with its item, when it writes on
    /// one.
    async fn start(&self, project: ProjectId, read: &Action) -> Result<Option<Started>, AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        let Some(stored) = work.tracker_action(project, read.id).await? else {
            return Ok(None);
        };
        if stored.version != read.version {
            return Ok(None);
        }
        let item = match stored.on.item() {
            Some(id) => match work.item_state(project, id).await? {
                Some(item) => Some(item),
                None => {
                    return Err(corrupt(format!(
                        "tracker action {} names item {id}, which is gone",
                        stored.id
                    )));
                }
            },
            None => None,
        };
        let mut running = stored.clone();
        let from = running.start(now).map_err(corrupt)?;
        if !work
            .update_tracker_action(project, &running, stored.version)
            .await?
        {
            return Ok(None);
        }
        work.commit_quietly().await?;
        Ok(Some(Started {
            action: running,
            from,
            item,
        }))
    }

    /// Records the call's outcome on the running action, as the module says, and what it tells of
    /// the runner's token.
    async fn record(
        &self,
        project: ProjectId,
        runner: MemberId,
        started: &Started,
        outcome: &Result<Read<Landed>, TrackerError>,
        state: &mut TokenState,
    ) -> Result<(), AppError> {
        let now = self.clock.now();
        let running = &started.action;
        let mut work = Work::begin_finishing(&*self.store, project, running.author).await?;
        let Some(stored) = work.tracker_action(project, running.id).await? else {
            return Ok(());
        };
        if stored.version != running.version {
            tracing::warn!(
                action = %running.id,
                outcome = ?outcome.as_ref().map(|read| &read.value),
                "a tracker action changed while its call ran; its outcome is not recorded"
            );
            return Ok(());
        }
        let mut moved = stored.clone();
        let from = started.from;
        let mut refused = None;
        match outcome {
            Ok(read) => {
                self.landed(&mut work, project, &mut moved, started, &read.value)
                    .await?;
                if read.value.wrote() {
                    work.record_tracker_write(project, runner, now).await?;
                    state.writes += 1;
                }
                state.allowance = state
                    .allowance
                    .answered(read.allowance.rest, read.allowance.graphql);
                work.put_tracker_allowance(project, &state.allowance)
                    .await?;
            }
            Err(TrackerError::Refused { reason }) => moved.block(now, reason).map_err(corrupt)?,
            Err(TrackerError::TokenRefused(reason)) => {
                if moved.author.is_some() {
                    moved.wait_for_token(now, from).map_err(corrupt)?;
                } else {
                    moved.defer(now, now, from).map_err(corrupt)?;
                }
                state.resting = true;
                refused = Some(*reason);
            }
            Err(TrackerError::RateLimited {
                retry_after,
                secondary,
            }) => {
                state.allowance = state.allowance.paused(now, *retry_after, *secondary);
                let until = state.allowance.paused_until.unwrap_or(now);
                moved.defer(now, until, from).map_err(corrupt)?;
                work.put_tracker_allowance(project, &state.allowance)
                    .await?;
            }
            Err(TrackerError::Transient { reason }) => {
                moved.miss(now, reason, from, false).map_err(corrupt)?;
            }
            Err(TrackerError::TimedOut) => {
                moved.miss(now, NO_ANSWER, from, true).map_err(corrupt)?;
            }
        }
        if !work
            .update_tracker_action(project, &moved, stored.version)
            .await?
        {
            return Err(corrupt(format!(
                "tracker action {} changed while it was read",
                stored.id
            )));
        }
        work.commit(&*self.notifier).await?;
        let used = state.token.as_ref().map(|usable| &usable.stamp);
        if let (Some(reason), Some(used)) = (refused, used) {
            self.credentials
                .mark_token_refused(project, runner, used, now, reason)
                .await
                .map_err(from_credentials)?;
        } else if outcome.as_ref().is_ok_and(|read| read.value.wrote())
            && let Err(error) = self.credentials.mark_used(project, runner, now).await
        {
            tracing::warn!(error = ?error, "a token's use could not be recorded");
        }
        Ok(())
    }

    /// Moves the running action, `started`, as what landed says, recording in `work` what
    /// follows from it: an opened or adopted issue becomes the item's reference and its
    /// publication, which asks for its board row; a written row is kept as the one last written.
    /// Only an action on an item's issue opens, adopts or writes a row.
    async fn landed(
        &self,
        work: &mut Work,
        project: ProjectId,
        moved: &mut Action,
        started: &Started,
        landed: &Landed,
    ) -> Result<(), AppError> {
        let now = self.clock.now();
        let item = started.item.as_ref();
        let item = || {
            item.ok_or_else(|| {
                corrupt(format!(
                    "tracker action {} landed on an item it does not name",
                    moved.id
                ))
            })
        };
        match landed {
            Landed::Withdrawn(reason) => moved.withdraw(now, reason).map_err(corrupt)?,
            Landed::NeedsToken => moved.wait_for_token(now, started.from).map_err(corrupt)?,
            Landed::Opened(reference) | Landed::Adopted(reference) => {
                let item = item()?;
                work.set_item_ref(project, item.id, reference).await?;
                work.record(
                    now,
                    EventKind::ItemPublished(ItemPublished {
                        item: item.id,
                        reference: reference.clone(),
                    }),
                )
                .await?;
                moved.succeed(now, &landed.result()).map_err(corrupt)?;
            }
            Landed::Row(row) => {
                let item = item()?;
                work.put_tracker_row(
                    project,
                    &WrittenRow {
                        item: item.id,
                        row: row.clone(),
                        at: now,
                        adopted: false,
                    },
                )
                .await?;
                moved.succeed(now, &landed.result()).map_err(corrupt)?;
            }
            Landed::Posted
            | Landed::Found
            | Landed::Closed
            | Landed::Labeled
            | Landed::LabelPresent => {
                moved.succeed(now, &landed.result()).map_err(corrupt)?;
            }
        }
        Ok(())
    }
}

/// Puts back, in `work`, what a stopped run left half made: every running write, and every
/// intent of a member's request older than any request waits, become unknown, so they are found
/// out before they are made again.
async fn put_back(
    work: &mut Work,
    project: ProjectId,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    for action in work.unfinished_tracker_actions(project).await? {
        let left = match action.state {
            ActionState::Running => true,
            ActionState::Held => now - action.updated_at >= HELD_LONGEST,
            ActionState::Queued
            | ActionState::Done
            | ActionState::Failed
            | ActionState::Blocked
            | ActionState::Cancelled
            | ActionState::WaitingForToken
            | ActionState::Unknown => false,
        };
        if left {
            outbox::move_action(&mut **work, project, action.id, |action| action.lose(now)).await?;
        }
    }
    Ok(())
}

fn corrupt(what: impl ToString) -> AppError {
    AppError::Store(StoreError::Corrupt {
        what: what.to_string(),
    })
}
