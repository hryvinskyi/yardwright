//! Opening an item's issue in the outside tracker while the member who asked waits for the
//! answer. It runs in three steps, none of which holds the store's write lock while the tracker
//! is asked:
//!
//! 1. the intent: in a short transaction, the opening is filed as held, under the member's
//!    token's login, so a worker never makes it while the call runs; an item whose issue was
//!    opened since the opening was planned gets none;
//! 2. the call, outside any transaction, with a deadline of three seconds;
//! 3. the outcome, in a second transaction: the item's reference is stored and its publication
//!    recorded, or the held opening is moved to where its failure leaves it — blocked when the
//!    tracker refused it, unknown when no answer came, so the worker finds out whether it
//!    landed. A limit the tracker set pauses the member's token until it ends, and a refusal of
//!    the token marks that token, never one the member stored since.
//!
//! A member with no usable token, or whose token the tracker asked yw to slow down for, changes
//! nothing: no intent is filed and the tracker is not asked.

use std::sync::Arc;

use time::Duration;

use yw_domain::event::{EventKind, ItemPublished};
use yw_domain::handle::Handle;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{ActionId, ItemId, MemberId};
use yw_domain::item::{ExternalRef, ItemState};
use yw_domain::member::ExternalLogin;
use yw_domain::settings::ProjectSettings;
use yw_domain::tracker::{
    ActionOn, ActionPayload, ActionState, CreateIssue, NewAction, Publication, PublishCase,
    PublishDecision, TokenAllowance, decide_publish,
};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, TrackerRefused};
use crate::outbox::{self, Enqueued};
use crate::ports::{
    Allowance, Clock, CredentialsError, EventNotifier, NewIssue, Store, StoreError, TokenStamp,
    Tracker, TrackerCredentials, TrackerError, UsableToken,
};
use crate::tracker_token::TrackerToken;
use crate::work::Work;

/// How long a member waits for the tracker to open an issue.
pub(crate) const CALL_DEADLINE: Duration = Duration::seconds(3);

/// What publishing an item asks for now.
#[derive(Debug)]
pub(crate) enum Plan {
    /// Nothing: the project writes to no tracker, or its rule does not publish the item now.
    Nothing,
    /// An opening of its issue is filed and not finished; it is not opened a second time.
    Pending,
    /// Its issue is opened now.
    Due(Due),
}

/// An item whose issue is opened now, and what opens it.
#[derive(Debug, Clone)]
pub(crate) struct Due {
    item: ItemId,
    member: MemberId,
    handle: Handle,
    issue: CreateIssue,
}

impl Due {
    /// The member's handle.
    pub(crate) const fn handle(&self) -> &Handle {
        &self.handle
    }

    /// The opening it makes.
    pub(crate) fn into_issue(self) -> CreateIssue {
        self.issue
    }
}

/// An opening filed as held, with the token its call runs under, the login that token signs in as
/// when it is known, and which stored token that is.
#[derive(Debug)]
pub(crate) struct Held {
    due: Due,
    login: Option<ExternalLogin>,
    token: TrackerToken,
    stamp: TokenStamp,
    action: ActionId,
}

/// What filing an opening as held came to.
#[derive(Debug)]
pub(crate) enum Hold {
    /// It is filed as held, for the call that follows.
    Held(Held),
    /// An unfinished opening was filed since it was planned; the issue follows from that one.
    Pending,
    /// The item's issue was opened since it was planned, as this one; nothing is filed.
    Published(ExternalRef),
}

/// What opening an issue while the member waited came to.
#[derive(Debug)]
pub(crate) enum OpenedNow {
    /// The tracker opened this issue.
    Opened(ExternalRef),
    /// An unfinished opening was filed elsewhere; the issue follows from that one.
    Pending,
    /// The item's issue was opened elsewhere since it was planned, as this one.
    Existing(ExternalRef),
}

/// What a held opening that failed becomes, as the change that asked for it happened or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OnTokenRefused {
    /// The change that asked for it did not happen: refused for its token, it is never made;
    /// lost, it is kept only if it landed.
    Block,
    /// The change that asked for it happened: refused for its token, it waits for the member's
    /// next token; lost, the worker makes it when it did not land.
    Wait,
}

/// An issue the tracker opened for a held opening, and what it said was left of the token's
/// allowance.
pub(crate) struct Opened {
    reference: ExternalRef,
    allowance: Allowance,
}

impl Opened {
    /// The issue, taken.
    pub(crate) fn into_reference(self) -> ExternalRef {
        self.reference
    }
}

/// Where publishing an item's issue stands for an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssueState {
    /// Its issue is this one.
    Opened(ExternalRef),
    /// Its opening is filed and not finished: the issue follows.
    Pending,
}

/// Opens items' issues while a member waits.
pub(crate) struct Publisher {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
    credentials: Arc<dyn TrackerCredentials>,
    tracker: Option<Arc<dyn Tracker>>,
}

impl Publisher {
    /// Builds it.
    pub(crate) fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
            credentials: deps.credentials(),
            tracker: deps.tracker.clone(),
        }
    }

    /// Whether this server can write to the tracker.
    pub(crate) fn connected(&self) -> bool {
        self.tracker.is_some()
    }

    /// The project's settings, read in `work`.
    ///
    /// # Errors
    /// [`AppError::StoredSettings`] when the stored settings no longer parse;
    /// [`AppError::Store`] when the store fails.
    pub(crate) async fn settings(&self, work: &mut Work) -> Result<ProjectSettings, AppError> {
        work.project_settings(&self.hot_rules).await
    }

    /// What publishing `item` asks for now, as `settings` say, read in `work`: `claiming` when
    /// the member is claiming it, `asked` when they ask for its issue.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub(crate) async fn plan(
        &self,
        work: &mut Work,
        actor: &Actor,
        settings: &ProjectSettings,
        item: &ItemState,
        claiming: bool,
        asked: bool,
    ) -> Result<Plan, AppError> {
        let Some(tracker) = settings.tracker() else {
            return Ok(Plan::Nothing);
        };
        let publication = tracker.publication(item.external_ref.as_ref());
        let case = PublishCase {
            publication: &publication,
            stage: item.stage,
            claiming,
            severity: item.severity,
            asked,
            repository: &item.repository,
        };
        let PublishDecision::Now(repo) = decide_publish(&case, tracker) else {
            return Ok(Plan::Nothing);
        };
        let project = actor.project;
        if outbox::opening_unfinished(&mut **work, project, item.id).await? {
            return Ok(Plan::Pending);
        }
        let handle = work
            .member(project, actor.member)
            .await?
            .ok_or_else(|| {
                AppError::Store(StoreError::Corrupt {
                    what: format!("member {} of a live session is gone", actor.member),
                })
            })?
            .handle;
        Ok(Plan::Due(Due {
            item: item.id,
            member: actor.member,
            handle,
            issue: outbox::opening_of(item, repo),
        }))
    }

    /// The usable token of the member `handle` names, the caller, with which stored token it is.
    ///
    /// # Errors
    /// [`TrackerRefused::NoConnection`] when this server cannot write to the tracker;
    /// [`TrackerRefused::NoToken`] when the member has no usable token; [`AppError::Store`] when
    /// the store fails.
    pub(crate) async fn usable_token(
        &self,
        actor: &Actor,
        handle: &Handle,
    ) -> Result<UsableToken, AppError> {
        if self.tracker.is_none() {
            return Err(TrackerRefused::NoConnection.into());
        }
        self.credentials
            .usable_token(actor.project, actor.member)
            .await
            .map_err(from_credentials)?
            .ok_or_else(|| {
                TrackerRefused::NoToken {
                    member: handle.clone(),
                }
                .into()
            })
    }

    /// The login the member's token signs in as, read before the intent's transaction opens.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub(crate) async fn login(&self, actor: &Actor) -> Result<Option<ExternalLogin>, AppError> {
        self.credentials
            .login_of(actor.project, actor.member)
            .await
            .map_err(from_credentials)
    }

    /// Files `due`'s opening as held in `work`, under the token's login. The item is read again
    /// in `work` first: one whose issue was opened since it was planned gets no opening, so an
    /// item gets one issue at most however many requests planned it.
    ///
    /// # Errors
    /// [`TrackerRefused::Paused`] while the member's token is paused; [`AppError::Store`] when
    /// the store fails.
    pub(crate) async fn file_in(
        &self,
        work: &mut Work,
        due: Due,
        token: UsableToken,
        login: Option<ExternalLogin>,
    ) -> Result<Hold, AppError> {
        let project = work.project_id();
        let now = self.clock.now();
        if let Some(reference) = self.published(work, due.item).await? {
            return Ok(Hold::Published(reference));
        }
        let paused = work
            .tracker_allowance(project, due.member)
            .await?
            .and_then(|allowance| allowance.paused_at(now));
        if let Some(until) = paused {
            return Err(TrackerRefused::Paused { until }.into());
        }
        let action = NewAction {
            on: ActionOn::Item(due.item),
            key: None,
            author: Some(due.member),
            payload: ActionPayload::CreateIssue(due.issue.clone()),
            login: login.clone(),
            held: true,
            at: now,
        };
        match outbox::enqueue(&mut **work, project, &action).await? {
            Enqueued::Inserted(action) => Ok(Hold::Held(Held {
                due,
                login,
                token: token.token,
                stamp: token.stamp,
                action,
            })),
            Enqueued::Merged(_) => Ok(Hold::Pending),
        }
    }

    /// The issue `item` is published as, read in `work`; `None` while it has none.
    async fn published(
        &self,
        work: &mut Work,
        item: ItemId,
    ) -> Result<Option<ExternalRef>, AppError> {
        let project = work.project_id();
        let settings = work.project_settings(&self.hot_rules).await?;
        let Some(tracker) = settings.tracker() else {
            return Ok(None);
        };
        let Some(state) = work.item_state(project, item).await? else {
            return Ok(None);
        };
        Ok(match tracker.publication(state.external_ref.as_ref()) {
            Publication::Published(reference) => Some(reference),
            Publication::Unpublished | Publication::Untracked(_) => None,
        })
    }

    /// Files `due`'s opening as held in a transaction of its own, as [`file_in`](Self::file_in)
    /// does.
    ///
    /// # Errors
    /// [`TrackerRefused::Paused`] while the member's token is paused; [`AppError::Store`] when
    /// the store fails.
    pub(crate) async fn hold(
        &self,
        actor: &Actor,
        due: Due,
        token: UsableToken,
    ) -> Result<Hold, AppError> {
        let login = self.login(actor).await?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let hold = self.file_in(&mut work, due, token, login).await?;
        if matches!(hold, Hold::Held(_)) {
            work.commit_quietly().await?;
        }
        Ok(hold)
    }

    /// Asks the tracker to open the held issue, outside any transaction.
    ///
    /// # Errors
    /// The tracker's failure.
    pub(crate) async fn call(&self, held: &Held) -> Result<Opened, TrackerError> {
        let Some(tracker) = &self.tracker else {
            return Err(TrackerError::Transient {
                reason: "no connection to the tracker".to_owned(),
            });
        };
        let issue = NewIssue {
            repo: held.due.issue.repo.clone(),
            title: held.due.issue.title.clone(),
            body: held.due.issue.body.marked(held.due.item),
            assignee: held.login.clone(),
        };
        let opened = tracker
            .create_issue(&held.token, &issue, CALL_DEADLINE)
            .await?;
        Ok(Opened {
            reference: held.due.issue.repo.issue(opened.value),
            allowance: opened.allowance,
        })
    }

    /// Records in `work` that the held issue is `opened`: the item's reference, its publication
    /// and the opening done, and the write and what the tracker said is left of the member's
    /// allowance, so the worker paces the writes that follow under the token.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails or another item holds the reference.
    pub(crate) async fn record_opened(
        &self,
        work: &mut Work,
        held: &Held,
        opened: &Opened,
    ) -> Result<(), AppError> {
        let project = work.project_id();
        let now = self.clock.now();
        let reference = &opened.reference;
        let member = held.due.member;
        work.record_tracker_write(project, member, now).await?;
        let known = work
            .tracker_allowance(project, member)
            .await?
            .unwrap_or_else(|| TokenAllowance::fresh(member));
        let answered = known.answered(opened.allowance.rest, opened.allowance.graphql);
        work.put_tracker_allowance(project, &answered).await?;
        work.set_item_ref(project, held.due.item, reference).await?;
        work.record(
            now,
            EventKind::ItemPublished(ItemPublished {
                item: held.due.item,
                reference: reference.clone(),
            }),
        )
        .await?;
        let result = reference.to_string();
        outbox::move_action(&mut **work, project, held.action, |action| {
            action.succeed(now, &result)
        })
        .await
    }

    /// Records that the token was used, now that the tracker took it. A failure to record it is
    /// logged and changes nothing.
    pub(crate) async fn mark_used(&self, actor: &Actor) {
        if let Err(error) = self
            .credentials
            .mark_used(actor.project, actor.member, self.clock.now())
            .await
        {
            tracing::warn!(error = ?error, "a token's use could not be recorded");
        }
    }

    /// Moves the held opening to where `error` leaves it, in a transaction of its own, and
    /// answers the refusal the member is shown. A limit the tracker set pauses the member's token
    /// in the same transaction, and the refusal names when it ends. The token the tracker refused
    /// is marked not usable, when it is still the one stored, and its member told.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub(crate) async fn record_failed(
        &self,
        actor: &Actor,
        held: &Held,
        error: &TrackerError,
        on_token_refused: OnTokenRefused,
    ) -> Result<AppError, AppError> {
        tracing::warn!(item = %held.due.item, error = ?error, "the tracker did not open an item's issue");
        let now = self.clock.now();
        let member = held.due.member;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let project = work.project_id();
        outbox::move_action(&mut *work, project, held.action, |action| match error {
            TrackerError::Refused { reason } => action.block(now, reason),
            TrackerError::TokenRefused(reason) => match on_token_refused {
                OnTokenRefused::Block => action.block(now, reason.key()),
                OnTokenRefused::Wait => action.wait_for_token(now, ActionState::Held),
            },
            TrackerError::RateLimited { .. }
            | TrackerError::Transient { .. }
            | TrackerError::TimedOut => match on_token_refused {
                OnTokenRefused::Block => action.lose_unasked(now),
                OnTokenRefused::Wait => action.lose(now),
            },
        })
        .await?;
        let paused_until = match error {
            TrackerError::RateLimited {
                retry_after,
                secondary,
            } => {
                let paused = work
                    .tracker_allowance(project, member)
                    .await?
                    .unwrap_or_else(|| TokenAllowance::fresh(member))
                    .paused(now, *retry_after, *secondary);
                work.put_tracker_allowance(project, &paused).await?;
                Some(paused.paused_until.unwrap_or(now))
            }
            _ => None,
        };
        work.commit_quietly().await?;
        let refusal = match error {
            TrackerError::TokenRefused(reason) => {
                self.credentials
                    .mark_token_refused(project, member, &held.stamp, now, *reason)
                    .await
                    .map_err(from_credentials)?;
                TrackerRefused::TokenRefusedNow {
                    member: held.due.handle.clone(),
                }
            }
            _ => match paused_until {
                Some(until) => TrackerRefused::Paused { until },
                None => TrackerRefused::CallFailed,
            },
        };
        Ok(refusal.into())
    }

    /// Opens the issue `due` names while the member waits, in its own transactions, and answers
    /// what came of it. When the call fails the held opening is left where the failure puts it,
    /// the refusal answered.
    ///
    /// # Errors
    /// [`TrackerRefused`] when the member has no usable token, their token is paused, or the call
    /// failed; [`AppError::Store`] when the store fails.
    pub(crate) async fn open_now(
        &self,
        actor: &Actor,
        due: Due,
        notifier: &dyn EventNotifier,
    ) -> Result<OpenedNow, AppError> {
        let token = self.usable_token(actor, &due.handle).await?;
        let held = match self.hold(actor, due, token).await? {
            Hold::Held(held) => held,
            Hold::Pending => return Ok(OpenedNow::Pending),
            Hold::Published(reference) => return Ok(OpenedNow::Existing(reference)),
        };
        let opened = match self.call(&held).await {
            Ok(opened) => opened,
            Err(error) => {
                return Err(self
                    .record_failed(actor, &held, &error, OnTokenRefused::Block)
                    .await?);
            }
        };
        let mut work = Work::begin_for(&*self.store, actor).await?;
        self.record_opened(&mut work, &held, &opened).await?;
        work.commit(notifier).await?;
        self.mark_used(actor).await;
        Ok(OpenedNow::Opened(opened.into_reference()))
    }
}

/// A failure of the credentials port as the use case reports it.
pub(crate) fn from_credentials(error: CredentialsError) -> AppError {
    match error {
        CredentialsError::Store(error) => AppError::Store(error),
        CredentialsError::Telling(error) => AppError::Store(StoreError::Backend(error)),
    }
}

#[cfg(test)]
mod tests;
