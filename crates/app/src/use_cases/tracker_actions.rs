//! Where a project's writes to the outside tracker stand, and what a person does about the ones
//! that need one: trying a blocked or failed one again, or dropping one. A write's author does it
//! for their own, and an admin for anyone's.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{ActionId, ItemId, MemberId, ProjectId};
use yw_domain::item::ExternalRef;
use yw_domain::settings::TrackerSettings;
use yw_domain::tracker::{
    Action, ActionOn, ActionPayload, ActionState, AddIssueLabel, LEDGER_WINDOW, NewAction,
    PassStop, TrackerPass, TrackerRepo,
};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing, TrackerRefused};
use crate::named::Names;
use crate::outbox::{self, Enqueued};
use crate::ports::{Clock, Store, StoreError, Tx, WrittenStatus};
use crate::use_cases::reader_pass::cursor::Cursor;
use crate::use_cases::tracker_forge::listing_source;
use crate::work::Work;

/// What an action cancelled by its own author keeps as the reason.
const CANCELLED_BY_AUTHOR: &str = "cancelled by its author";

/// What an action an admin cancelled for someone else keeps as the reason.
const CANCELLED_BY_ADMIN: &str = "cancelled by an admin";

/// What filing a verified label event did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelFiling {
    /// The new action that will make the write.
    Inserted(Action),
    /// The action already filed for this same event, proof, issue and author.
    Replayed(Action),
    /// The event is already filed with a different proof, issue, label or author.
    Conflict,
}

/// Files a label on an item after the caller has authorized its author, issue and proof.
/// The transaction must hold the project's write lock.
///
/// # Errors
/// [`AppError::Store`] when the store fails.
pub async fn queue_issue_label(
    tx: &mut dyn Tx,
    project: ProjectId,
    item: ItemId,
    author: MemberId,
    label: AddIssueLabel,
    at: OffsetDateTime,
) -> Result<LabelFiling, AppError> {
    if let Some(action) = tx
        .tracker_issue_label(project, item, &label.run, label.event)
        .await?
    {
        return Ok(
            if action.author == Some(author)
                && action.payload == ActionPayload::AddIssueLabel(label)
            {
                LabelFiling::Replayed(action)
            } else {
                LabelFiling::Conflict
            },
        );
    }

    let new = NewAction {
        on: ActionOn::Item(item),
        key: None,
        author: Some(author),
        payload: ActionPayload::AddIssueLabel(label),
        login: None,
        held: false,
        at,
    };
    let Enqueued::Inserted(id) = outbox::enqueue(tx, project, &new).await? else {
        return Err(AppError::Store(StoreError::Corrupt {
            what: "an issue label was merged into another tracker action".to_owned(),
        }));
    };
    let action = tx.tracker_action(project, id).await?.ok_or_else(|| {
        AppError::Store(StoreError::Corrupt {
            what: format!("tracker action {id} was filed and is gone"),
        })
    })?;
    Ok(LabelFiling::Inserted(action))
}

/// When a scheduled pass over the project last ended, how it stopped when it stopped before its
/// end, and what it could not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassEnded {
    /// The pass.
    pub pass: TrackerPass,
    /// When it last ended; `None` before it first did.
    pub at: Option<OffsetDateTime>,
    /// How its last run stopped before its end; `None` when it ran to its end.
    pub stopped: Option<PassStop>,
    /// What its last run could not read from the tracker, each named as its step is.
    pub unread: Vec<String>,
    /// For the forge, where each repository's listing of pull requests left off: the newest
    /// change it read; a repository not listed yet is left out. Empty for the other passes.
    pub cursors: Vec<(TrackerRepo, OffsetDateTime)>,
}

/// An action, with whom and what it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionLine {
    /// The action.
    pub action: Action,
    /// The handle of its author, when a member's change filed it.
    pub author: Option<Handle>,
    /// Its item's reference, when it writes on an item's issue and the item has one.
    pub item_ref: Option<ExternalRef>,
}

/// The line of `action`, read in `work`.
pub(crate) async fn line_of(
    work: &mut Work,
    names: &Names,
    action: Action,
) -> Result<ActionLine, AppError> {
    let project = work.project_id();
    let item_ref = match action.on.item() {
        Some(item) => work
            .item_state(project, item)
            .await?
            .and_then(|item| item.external_ref),
        None => None,
    };
    let author = action
        .author
        .map(|member| names.handle(member))
        .transpose()?;
    Ok(ActionLine {
        action,
        author,
        item_ref,
    })
}

/// Where a project's writes to the tracker stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackerStatusReport {
    /// How many actions are in each state; a state no action is in is left out.
    pub counts: Vec<(ActionState, u64)>,
    /// The members whose token the tracker asked yw to slow down for, each with when the pause
    /// ends.
    pub paused: Vec<(Handle, OffsetDateTime)>,
    /// When each scheduled pass last ended.
    pub passes: Vec<PassEnded>,
    /// The blocked and failed actions, in the order filed.
    pub needs_attention: Vec<ActionLine>,
    /// Each member whose token wrote to the tracker in the last hour, with how many writes it
    /// made, whatever made them, by handle.
    pub writes: Vec<(Handle, u64)>,
    /// The commit statuses the forge wrote in the last hour and still stands behind, oldest
    /// first.
    pub statuses: Vec<WrittenStatus>,
}

/// Shows any member of a project with a tracker where its writes stand.
pub struct TrackerStatus {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
}

impl TrackerStatus {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
        }
    }

    /// The project's report.
    ///
    /// # Errors
    /// [`TrackerRefused::Off`] when the project names no tracker; [`AppError::Store`] when the
    /// store fails.
    pub async fn execute(&self, actor: &Actor) -> Result<TrackerStatusReport, AppError> {
        let now = self.clock.now();
        let project = actor.project;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let tracker = tracked(&mut work, &self.hot_rules).await?;
        let names = Names::load(&mut work).await?;
        let counts = work.tracker_action_counts(project).await?;
        let mut paused = Vec::new();
        for allowance in work.tracker_allowances(project).await? {
            if let Some(until) = allowance.paused_at(now) {
                paused.push((names.handle(allowance.member)?, until));
            }
        }
        let mut passes = Vec::new();
        for pass in TrackerPass::ALL {
            let record = work.tracker_pass(project, pass).await?;
            let mut cursors = Vec::new();
            if pass == TrackerPass::Forge {
                for tracked in tracker.repos() {
                    let kept = work
                        .tracker_cursor(project, &listing_source(&tracked.repo))
                        .await?;
                    if let Some(cursor) = kept.as_deref().and_then(Cursor::parse) {
                        cursors.push((tracked.repo.clone(), cursor.since));
                    }
                }
            }
            passes.push(PassEnded {
                pass,
                at: record.as_ref().and_then(|record| record.last_ended_at),
                unread: record
                    .as_ref()
                    .map(|record| record.unread.clone())
                    .unwrap_or_default(),
                stopped: record.and_then(|record| record.stopped),
                cursors,
            });
        }
        let mut needs_attention = Vec::new();
        for action in work
            .tracker_actions_in(project, &[ActionState::Blocked, ActionState::Failed])
            .await?
        {
            needs_attention.push(line_of(&mut work, &names, action).await?);
        }
        let since = now - LEDGER_WINDOW;
        let mut writes = Vec::new();
        for member in work.members(project).await? {
            let written = work.tracker_writes_since(project, member.id, since).await?;
            if written > 0 {
                writes.push((member.handle, written));
            }
        }
        writes.sort_by(|a, b| a.0.cmp(&b.0));
        let statuses = work.forge_statuses_since(project, since).await?;
        Ok(TrackerStatusReport {
            counts,
            paused,
            passes,
            needs_attention,
            writes,
            statuses,
        })
    }
}

/// Lets its author, or an admin, try a blocked or failed action again, with every attempt back.
/// One blocked because its author left the project is written with the admin's own token from
/// then on.
pub struct RetryTrackerAction {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
}

impl RetryTrackerAction {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
        }
    }

    /// Queues `action` again, and answers its line.
    ///
    /// # Errors
    /// [`TrackerRefused::Off`] when the project names no tracker; [`AppError::NotFound`] for an
    /// action the project does not have; [`AppError::Forbidden`] unless the actor filed it or is
    /// an admin; [`TrackerRefused::NotRetryable`] unless it is blocked or failed;
    /// [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor, action: ActionId) -> Result<ActionLine, AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        tracked(&mut work, &self.hot_rules).await?;
        let stored = action_settled_by(&mut work, actor, action).await?;
        let mut retried = stored.clone();
        let taken_over =
            retried
                .retry(now, actor.member)
                .map_err(|refused| TrackerRefused::NotRetryable {
                    action,
                    state: refused.from,
                })?;
        store(&mut work, &retried, &stored).await?;
        let names = Names::load(&mut work).await?;
        let line = line_of(&mut work, &names, retried).await?;
        work.commit_quietly().await?;
        tracing::info!(
            action = %action,
            by = %actor.member,
            taken_over,
            "a tracker action was queued again"
        );
        Ok(line)
    }
}

/// Lets its author, or an admin, drop an action that waits, is blocked or failed, so it is never
/// made.
pub struct CancelTrackerAction {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
}

impl CancelTrackerAction {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
        }
    }

    /// Cancels `action`, and answers its line.
    ///
    /// # Errors
    /// [`TrackerRefused::Off`] when the project names no tracker; [`AppError::NotFound`] for an
    /// action the project does not have; [`AppError::Forbidden`] unless the actor filed it or is
    /// an admin; [`TrackerRefused::NotCancellable`] unless it is queued, waits for a token, is
    /// blocked or failed; [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor, action: ActionId) -> Result<ActionLine, AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        tracked(&mut work, &self.hot_rules).await?;
        let stored = action_settled_by(&mut work, actor, action).await?;
        let reason = if stored.author == Some(actor.member) {
            CANCELLED_BY_AUTHOR
        } else {
            CANCELLED_BY_ADMIN
        };
        let mut cancelled = stored.clone();
        cancelled
            .cancel(now, reason)
            .map_err(|refused| TrackerRefused::NotCancellable {
                action,
                state: refused.from,
            })?;
        store(&mut work, &cancelled, &stored).await?;
        let names = Names::load(&mut work).await?;
        let line = line_of(&mut work, &names, cancelled).await?;
        work.commit_quietly().await?;
        Ok(line)
    }
}

/// The tracker the project names; refuses a project that names none.
async fn tracked(
    work: &mut Work,
    hot_rules: &HotRuleRegistry,
) -> Result<TrackerSettings, AppError> {
    let settings = work.project_settings(hot_rules).await?;
    settings
        .tracker()
        .cloned()
        .ok_or_else(|| TrackerRefused::Off.into())
}

/// The project's action of this id; refuses an actor who may neither retry nor cancel it.
async fn action_settled_by(
    work: &mut Work,
    actor: &Actor,
    action: ActionId,
) -> Result<Action, AppError> {
    let project = work.project_id();
    let stored = work
        .tracker_action(project, action)
        .await?
        .ok_or(AppError::NotFound(Missing::Action(action)))?;
    if stored.is_settled_by(actor.member, actor.role) {
        Ok(stored)
    } else {
        Err(AppError::Forbidden)
    }
}

/// Stores `moved`, read as `read`, in the transaction that holds the write lock.
async fn store(work: &mut Work, moved: &Action, read: &Action) -> Result<(), AppError> {
    let project = work.project_id();
    if work
        .update_tracker_action(project, moved, read.version)
        .await?
    {
        Ok(())
    } else {
        Err(AppError::Store(StoreError::Corrupt {
            what: format!("tracker action {} changed while it was read", read.id),
        }))
    }
}
