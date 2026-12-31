//! A write waiting to be made in the outside tracker, the states it passes through, and the moves
//! between them that yw makes by itself; the worker that makes the writes moves it the rest of
//! the way.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use super::kinds::{
    AddIssueLabelRules, CloseRules, CommentRules, CreateIssueRules, KindRules, SetFieldsRules,
};
use super::pacing::{MOST_ATTEMPTS, retry_wait};
use super::values::{
    CloseReason, CommentBody, CommentKey, CommentMarker, IssueBody, IssueLabel, IssueNumber,
    LabelEventRef, LabelRun, TrackerRepo,
};
use crate::commit::CommitSha;
use crate::ids::{ActionId, ItemId, MemberId};
use crate::item::Title;
use crate::member::{ExternalLogin, Role};
use crate::review::PrRef;

/// What blocks a member's unfinished actions once the member is removed from the project.
const MEMBER_REMOVED: &str = "member_removed";

/// Why a write is unknown that a refused request sent.
const UNASKED: &str = "asking_request_refused";

/// Why a write that waits is looked for before it is made: nobody knows whether it landed.
const LANDED_UNKNOWN: &str = "may_have_landed";

/// What an action writes on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ActionOn {
    /// The issue of an item, which the item's reference names once the issue is open.
    Item(ItemId),
    /// An issue or pull request named outright, which no item stands for.
    Target(ActionTarget),
}

impl ActionOn {
    /// The item, when it writes on an item's issue.
    pub const fn item(&self) -> Option<ItemId> {
        match self {
            Self::Item(item) => Some(*item),
            Self::Target(_) => None,
        }
    }
}

/// An issue or pull request of the tracker, named by its repository and number.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ActionTarget {
    /// Its repository.
    pub repo: TrackerRepo,
    /// Its number there.
    pub number: IssueNumber,
}

/// Where an action stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ActionState {
    /// Waiting for the worker.
    Queued,
    /// Taken by a member's own request, which makes the write itself while it waits.
    Held,
    /// Taken by the worker, which is making the write.
    Running,
    /// Made.
    Done,
    /// Given up after its attempts ran out.
    Failed,
    /// Never to be made: the tracker refused it for good, or it can no longer be made for whom it
    /// was filed.
    Blocked,
    /// Never to be made: a later action took its place.
    Cancelled,
    /// Waiting for its author to store a token the tracker takes.
    WaitingForToken,
    /// Its write may or may not have landed; the worker finds out before it writes again.
    Unknown,
}

impl ActionState {
    /// Every state.
    pub const ALL: [Self; 9] = [
        Self::Queued,
        Self::Held,
        Self::Running,
        Self::Done,
        Self::Failed,
        Self::Blocked,
        Self::Cancelled,
        Self::WaitingForToken,
        Self::Unknown,
    ];

    /// The name the state is stored by.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Held => "held",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Blocked => "blocked",
            Self::Cancelled => "cancelled",
            Self::WaitingForToken => "waiting_for_token",
            Self::Unknown => "unknown",
        }
    }

    /// The state stored by `key`, if any.
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.key() == key)
    }

    /// Whether nothing more happens to an action in this state.
    pub const fn is_finished(self) -> bool {
        matches!(
            self,
            Self::Done | Self::Failed | Self::Blocked | Self::Cancelled
        )
    }
}

/// The kinds of write yw makes in the tracker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ActionKind {
    /// Opens an issue for an item.
    CreateIssue,
    /// Writes an item's row on the board: its column and its mapped fields.
    SetFields,
    /// Posts a comment on an item's issue.
    Comment,
    /// Closes an item's issue.
    Close,
    /// Adds an existing label to an item's issue.
    AddIssueLabel,
}

impl ActionKind {
    /// Every kind.
    pub const ALL: [Self; 5] = [
        Self::CreateIssue,
        Self::SetFields,
        Self::Comment,
        Self::Close,
        Self::AddIssueLabel,
    ];

    /// The name the kind is stored by.
    pub const fn key(self) -> &'static str {
        match self {
            Self::CreateIssue => "create_issue",
            Self::SetFields => "set_fields",
            Self::Comment => "comment",
            Self::Close => "close",
            Self::AddIssueLabel => "add_issue_label",
        }
    }

    /// The kind stored by `key`, if any.
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.key() == key)
    }

    /// The rules actions of this kind follow.
    pub fn rules(self) -> &'static dyn KindRules {
        match self {
            Self::CreateIssue => &CreateIssueRules,
            Self::SetFields => &SetFieldsRules,
            Self::Comment => &CommentRules,
            Self::Close => &CloseRules,
            Self::AddIssueLabel => &AddIssueLabelRules,
        }
    }
}

/// The issue an action opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateIssue {
    /// The repository it is opened in.
    pub repo: TrackerRepo,
    /// Its title.
    pub title: Title,
    /// Its text, without the marker the write adds.
    pub body: IssueBody,
}

/// The comment an action posts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    /// Its text, without its marker.
    pub body: CommentBody,
    /// The marker the write ends it with.
    pub marker: CommentMarker,
}

/// The close an action makes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Close {
    /// How the issue is marked as having ended.
    pub reason: CloseReason,
    /// The comment posted before it closes, if any.
    pub comment: Option<CommentBody>,
}

/// The verified event for which an issue gets a label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelEvent {
    /// A release that includes the item's pull request.
    Delivered,
    /// Closure attributed to the item's run.
    Closed,
}

impl LabelEvent {
    /// The stored event name.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Delivered => "delivered",
            Self::Closed => "closed",
        }
    }
}

/// One verified event's additive label write for an item's issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddIssueLabel {
    /// The issue named by the proof when the action was filed.
    pub target: ActionTarget,
    /// The existing repository label to add.
    pub label: IssueLabel,
    /// The run the proof covers.
    pub run: LabelRun,
    /// What happened to the work.
    pub event: LabelEvent,
    /// The release or closure event named by the proof.
    pub event_ref: LabelEventRef,
    /// The pull request of the work.
    pub pr: PrRef,
    /// The checked commit of the pull request.
    pub checked_sha: CommitSha,
}

/// What an action writes. A board update carries nothing: it writes the row as the item is when
/// it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActionPayload {
    /// Opens an issue.
    CreateIssue(CreateIssue),
    /// Writes the item's row on the board.
    SetFields,
    /// Posts a comment.
    Comment(Comment),
    /// Closes the issue.
    Close(Close),
    /// Adds an existing label to the issue.
    AddIssueLabel(AddIssueLabel),
}

impl ActionPayload {
    /// The kind of write.
    pub const fn kind(&self) -> ActionKind {
        match self {
            Self::CreateIssue(_) => ActionKind::CreateIssue,
            Self::SetFields => ActionKind::SetFields,
            Self::Comment(_) => ActionKind::Comment,
            Self::Close(_) => ActionKind::Close,
            Self::AddIssueLabel(_) => ActionKind::AddIssueLabel,
        }
    }
}

/// A move an action's state does not allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a tracker action that is {} cannot become {}", from.key(), to.key())]
pub struct ActionTransitionError {
    /// The state it is in.
    pub from: ActionState,
    /// The state it was asked to move to.
    pub to: ActionState,
}

/// A write to the tracker for one item, as stored. Every move of its state counts one version
/// more, so that a write of the action read at an older version is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    /// Its id, in the order it was filed.
    pub id: ActionId,
    /// What it writes on: an item's issue, or an issue or pull request named outright.
    pub on: ActionOn,
    /// The key a member filed it under, unique in its project, when one did.
    pub key: Option<CommentKey>,
    /// The member whose change asked for it, and whose token it is written with; `None` when
    /// nobody's change did (a merge the forge reported), and the tracker's reader writes it.
    pub author: Option<MemberId>,
    /// What it writes.
    pub payload: ActionPayload,
    /// The tracker logins a write of it may already have been made under, as far as yw knows them:
    /// that of the member whose own request filed it, and those of authors who left the project.
    pub logins: Vec<ExternalLogin>,
    /// Where it stands.
    pub state: ActionState,
    /// How many times a write was tried.
    pub attempts: u32,
    /// The instant before which it is not tried again, if any.
    pub not_before: Option<OffsetDateTime>,
    /// Why its last attempt did not land, or why it is blocked.
    pub last_error: Option<String>,
    /// What it left behind: the reference of the issue it opened, or why it was cancelled.
    pub result: Option<String>,
    /// How many times it was stored.
    pub version: u32,
    /// When it was filed.
    pub created_at: OffsetDateTime,
    /// When it last changed.
    pub updated_at: OffsetDateTime,
}

impl Action {
    /// A held or running write landed, leaving `result` behind.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it is held or running.
    pub fn succeed(
        &mut self,
        at: OffsetDateTime,
        result: &str,
    ) -> Result<(), ActionTransitionError> {
        self.only_from(
            &[ActionState::Held, ActionState::Running],
            ActionState::Done,
        )?;
        self.result = Some(result.to_owned());
        self.moved(at, ActionState::Done);
        Ok(())
    }

    /// A held or running write was sent and its answer never came, or whoever made it stopped
    /// before it said, so nobody knows whether it landed.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it is held or running.
    pub fn lose(&mut self, at: OffsetDateTime) -> Result<(), ActionTransitionError> {
        self.only_from(
            &[ActionState::Held, ActionState::Running],
            ActionState::Unknown,
        )?;
        self.moved(at, ActionState::Unknown);
        Ok(())
    }

    /// A held write was sent for a request that was then refused, and its answer never came:
    /// nobody knows whether it landed, and since the change that asked for it did not happen, it
    /// is kept only when it did.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it is held.
    pub fn lose_unasked(&mut self, at: OffsetDateTime) -> Result<(), ActionTransitionError> {
        self.only_from(&[ActionState::Held], ActionState::Unknown)?;
        self.last_error = Some(UNASKED.to_owned());
        self.moved(at, ActionState::Unknown);
        Ok(())
    }

    /// Whether it was lost for a request that was refused, as [`Action::lose_unasked`] says.
    pub fn was_unasked(&self) -> bool {
        self.last_error.as_deref() == Some(UNASKED)
    }

    /// The worker takes it to make its write, and answers the state it left: a write that was
    /// unknown is found out before it is made again.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it is queued or unknown.
    pub fn start(&mut self, at: OffsetDateTime) -> Result<ActionState, ActionTransitionError> {
        let from = self.state;
        self.only_from(
            &[ActionState::Queued, ActionState::Unknown],
            ActionState::Running,
        )?;
        self.moved(at, ActionState::Running);
        Ok(from)
    }

    /// Whether its write may already have landed, `from` being the state it was started from: it
    /// was unknown, tried before, or sent once under a login it keeps.
    /// Such a write is looked for before it is made again.
    pub fn may_have_landed(&self, from: ActionState) -> bool {
        from == ActionState::Unknown
            || self.attempts > 0
            || !self.logins.is_empty()
            || self.waits_in_doubt()
    }

    /// Whether it started to wait while nobody knew whether it had landed.
    fn waits_in_doubt(&self) -> bool {
        self.last_error.as_deref() == Some(LANDED_UNKNOWN)
    }

    /// Whether it may run and nobody knows whether an earlier attempt landed: that is found out
    /// before anything else is written.
    pub fn is_in_doubt(&self) -> bool {
        self.state == ActionState::Unknown
            || (self.state == ActionState::Queued && self.waits_in_doubt())
    }

    /// What went wrong with it, or why it is blocked; `None` when nothing did. Not knowing whether
    /// it landed is no such reason.
    pub fn trouble(&self) -> Option<&str> {
        self.last_error
            .as_deref()
            .filter(|reason| *reason != LANDED_UNKNOWN)
    }

    /// The running write missed, for `reason`: it spends an attempt and waits longer after each
    /// one, and gives up once its attempts run out. One that may have landed (its answer never
    /// came, or an earlier attempt was in doubt when it started) is found out before it is written
    /// again.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it is running.
    pub fn miss(
        &mut self,
        at: OffsetDateTime,
        reason: &str,
        from: ActionState,
        may_have_landed: bool,
    ) -> Result<(), ActionTransitionError> {
        let attempts = self.attempts + 1;
        let in_doubt = from == ActionState::Unknown || self.waits_in_doubt();
        let to = if attempts >= MOST_ATTEMPTS {
            ActionState::Failed
        } else if may_have_landed || in_doubt {
            ActionState::Unknown
        } else {
            ActionState::Queued
        };
        self.only_from(&[ActionState::Running], to)?;
        self.attempts = attempts;
        self.last_error = Some(reason.to_owned());
        self.not_before = (to != ActionState::Failed).then(|| at + retry_wait(attempts));
        self.moved(at, to);
        Ok(())
    }

    /// The running write is put off until `until` (a limit the tracker set), spending no
    /// attempt, and goes back to `from`, the state it was started from.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it is running and `from` is queued or unknown.
    pub fn defer(
        &mut self,
        at: OffsetDateTime,
        until: OffsetDateTime,
        from: ActionState,
    ) -> Result<(), ActionTransitionError> {
        self.only_from(&[ActionState::Running], from)?;
        if !matches!(from, ActionState::Queued | ActionState::Unknown) {
            return Err(ActionTransitionError {
                from: self.state,
                to: from,
            });
        }
        self.not_before = Some(until);
        self.moved(at, from);
        Ok(())
    }

    /// The running write found nothing left to write, for `reason`, and is withdrawn.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it is running.
    pub fn withdraw(
        &mut self,
        at: OffsetDateTime,
        reason: &str,
    ) -> Result<(), ActionTransitionError> {
        self.only_from(&[ActionState::Running], ActionState::Cancelled)?;
        self.result = Some(reason.to_owned());
        self.moved(at, ActionState::Cancelled);
        Ok(())
    }

    /// Whether `member`, whose role is `role`, may try it again or drop it: its author may, and an
    /// admin may whoever filed it.
    pub fn is_settled_by(&self, member: MemberId, role: Role) -> bool {
        role.is_admin() || self.author == Some(member)
    }

    /// `by` tries a blocked or failed action again, with every attempt back. An earlier attempt may
    /// have landed all the same, so its write is looked for first. One blocked because its author
    /// left the project uses the token of `by` only if transferable. Returns whether it is.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it is blocked or failed and any required transfer is allowed.
    pub fn retry(
        &mut self,
        at: OffsetDateTime,
        by: MemberId,
    ) -> Result<bool, ActionTransitionError> {
        self.only_from(
            &[ActionState::Blocked, ActionState::Failed],
            ActionState::Queued,
        )?;
        let taken_over = self.state == ActionState::Blocked
            && self.last_error.as_deref() == Some(MEMBER_REMOVED);
        if taken_over && !self.payload.kind().rules().transferable() {
            return Err(ActionTransitionError {
                from: self.state,
                to: ActionState::Queued,
            });
        }
        if taken_over {
            self.author = Some(by);
        }
        self.attempts = 0;
        self.not_before = None;
        self.last_error = Some(LANDED_UNKNOWN.to_owned());
        self.moved(at, ActionState::Queued);
        Ok(taken_over)
    }

    /// It is never to be made, for `reason`. Blocking spends no attempt.
    ///
    /// # Errors
    /// [`ActionTransitionError`] when it is already finished.
    pub fn block(&mut self, at: OffsetDateTime, reason: &str) -> Result<(), ActionTransitionError> {
        if self.state.is_finished() {
            return Err(ActionTransitionError {
                from: self.state,
                to: ActionState::Blocked,
            });
        }
        self.last_error = Some(reason.to_owned());
        self.moved(at, ActionState::Blocked);
        Ok(())
    }

    /// Its author left the project, and nothing is written in their name any more. `login` is
    /// theirs, under which an attempt may have landed as under those of the authors before them.
    ///
    /// # Errors
    /// [`ActionTransitionError`] when it is already finished.
    pub fn lose_author(
        &mut self,
        at: OffsetDateTime,
        login: Option<&ExternalLogin>,
    ) -> Result<(), ActionTransitionError> {
        self.block(at, MEMBER_REMOVED)?;
        if let Some(login) = login
            && !self.logins.iter().any(|kept| kept.is_same_as(login))
        {
            self.logins.push(login.clone());
        }
        Ok(())
    }

    /// The tracker refused its author's token, or its author has none yw can use, so it waits
    /// until they store another. `from` is the state a running write was started from, and a held
    /// one's own: a write started while nobody knew whether it had landed keeps that fact while it
    /// waits, so it is looked for before it is made again. Waiting spends no attempt.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it is held or running.
    pub fn wait_for_token(
        &mut self,
        at: OffsetDateTime,
        from: ActionState,
    ) -> Result<(), ActionTransitionError> {
        self.only_from(
            &[ActionState::Held, ActionState::Running],
            ActionState::WaitingForToken,
        )?;
        if from == ActionState::Unknown && !self.was_unasked() {
            self.last_error = Some(LANDED_UNKNOWN.to_owned());
        }
        self.moved(at, ActionState::WaitingForToken);
        Ok(())
    }

    /// Its author stored a token, so it goes back in the queue; one nobody knew had landed or not
    /// when it started to wait is unknown again, and found out before it is made.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it waits for a token.
    pub fn requeue(&mut self, at: OffsetDateTime) -> Result<(), ActionTransitionError> {
        let in_doubt = self.waits_in_doubt();
        let to = if in_doubt || self.was_unasked() {
            ActionState::Unknown
        } else {
            ActionState::Queued
        };
        self.only_from(&[ActionState::WaitingForToken], to)?;
        if in_doubt {
            self.last_error = None;
        }
        self.moved(at, to);
        Ok(())
    }

    /// It is never to be made, for `reason`: a later action took its place before it started,
    /// or its author or an admin dropped it while it waited, or once it was blocked or failed.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it is queued, waits for a token, is blocked or failed.
    pub fn cancel(
        &mut self,
        at: OffsetDateTime,
        reason: &str,
    ) -> Result<(), ActionTransitionError> {
        self.only_from(
            &[
                ActionState::Queued,
                ActionState::WaitingForToken,
                ActionState::Blocked,
                ActionState::Failed,
            ],
            ActionState::Cancelled,
        )?;
        self.result = Some(reason.to_owned());
        self.moved(at, ActionState::Cancelled);
        Ok(())
    }

    fn only_from(
        &self,
        allowed: &[ActionState],
        to: ActionState,
    ) -> Result<(), ActionTransitionError> {
        if allowed.contains(&self.state) {
            Ok(())
        } else {
            Err(ActionTransitionError {
                from: self.state,
                to,
            })
        }
    }

    fn moved(&mut self, at: OffsetDateTime, to: ActionState) {
        self.state = to;
        self.version += 1;
        self.updated_at = at;
    }
}

/// An action to be filed. It starts queued, or held when a member's own request makes its write
/// while it waits; with no attempt made, at its first version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAction {
    /// What it writes on.
    pub on: ActionOn,
    /// The key a member files it under, if any.
    pub key: Option<CommentKey>,
    /// The member whose change asked for it, if any.
    pub author: Option<MemberId>,
    /// What it writes.
    pub payload: ActionPayload,
    /// The tracker login a member's own request files it under.
    pub login: Option<ExternalLogin>,
    /// Whether a member's own request holds it.
    pub held: bool,
    /// When it is filed.
    pub at: OffsetDateTime,
}

impl NewAction {
    /// The state it is filed in.
    pub const fn state(&self) -> ActionState {
        if self.held {
            ActionState::Held
        } else {
            ActionState::Queued
        }
    }
}
