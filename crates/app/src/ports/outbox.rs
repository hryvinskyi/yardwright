//! The rows the store keeps of yw's writes to the outside tracker: the actions waiting to be made
//! or made, what is left of each token's allowance and the writes made under it, the row last
//! written for each item, where each reading of the tracker left off, and the hold, last end,
//! early stop and unread sources of each pass that runs on a schedule.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{ActionId, ItemId, MemberId, ProjectId};
use yw_domain::tracker::{
    Action, ActionState, ActionTarget, CommentKey, LabelEvent, LabelRun, NewAction, PassStop,
    TokenAllowance, TrackerPass, WrittenRow,
};

use super::store::StoreResult;

/// The source of the merges read from the project's own events. Its cursor is the id of the newest
/// one read, written as a number, so it changes with the ids of the events when a project moves; the
/// cursor of every other source is a place the tracker gave or a time, and no id.
pub const PULLS_CURSOR: &str = "pulls";

/// Where a pass over a project stands: who holds the project, when it last ended, and how it
/// stopped when its last run stopped before its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassRecord {
    /// Until when a running pass holds the project; `None` while none runs.
    pub leased_until: Option<OffsetDateTime>,
    /// When the pass last ended; `None` before it first ended.
    pub last_ended_at: Option<OffsetDateTime>,
    /// How its last run stopped before its end; `None` when it ran to its end.
    pub stopped: Option<PassStop>,
    /// What its last run could not read from the tracker, each named as its step is.
    pub unread: Vec<String>,
}

/// The tracker actions. An action is filed in the transaction of the change that asked for it,
/// so it exists exactly when that change committed; ids grow in the order actions are filed.
#[async_trait]
pub trait TrackerActionRows: Send {
    /// Files an action, queued or held, with no attempt made, at its first version.
    ///
    /// The transaction fails to commit when the action's item is not an item of the project, or
    /// its author not a member of it. Fails with [`StoreError::Duplicate`] when its key is the key
    /// of another action of the project.
    ///
    /// [`StoreError::Duplicate`]: super::StoreError::Duplicate
    async fn insert_tracker_action(
        &mut self,
        project: ProjectId,
        action: &NewAction,
    ) -> StoreResult<ActionId>;
    /// The action of this id.
    async fn tracker_action(
        &mut self,
        project: ProjectId,
        id: ActionId,
    ) -> StoreResult<Option<Action>>;
    /// Every action of the item, finished or not, in the order filed.
    async fn tracker_actions_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<Action>>;
    /// Every action on the issue or pull request `target` names outright, finished or not, in
    /// the order filed.
    async fn tracker_actions_on_target(
        &mut self,
        project: ProjectId,
        target: &ActionTarget,
    ) -> StoreResult<Vec<Action>>;
    /// The action filed under `key`.
    async fn tracker_action_by_key(
        &mut self,
        project: ProjectId,
        key: &CommentKey,
    ) -> StoreResult<Option<Action>>;
    /// The label action filed for an item by this run and event in the project.
    async fn tracker_issue_label(
        &mut self,
        project: ProjectId,
        item: ItemId,
        run: &LabelRun,
        event: LabelEvent,
    ) -> StoreResult<Option<Action>>;
    /// The member's unfinished actions, in the order filed.
    async fn unfinished_tracker_actions_by(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<Action>>;
    /// Every unfinished action of the project, in the order filed.
    async fn unfinished_tracker_actions(&mut self, project: ProjectId) -> StoreResult<Vec<Action>>;
    /// The project's actions in one of `states`, in the order filed.
    async fn tracker_actions_in(
        &mut self,
        project: ProjectId,
        states: &[ActionState],
    ) -> StoreResult<Vec<Action>>;
    /// How many of the project's actions are in each state; a state no action is in is left out.
    async fn tracker_action_counts(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(ActionState, u64)>>;
    /// Stores `action` as it is now, when the stored one is still at version `read_at`; `false`,
    /// storing nothing, when it is not, or when the project has no action of its id.
    async fn update_tracker_action(
        &mut self,
        project: ProjectId,
        action: &Action,
        read_at: u32,
    ) -> StoreResult<bool>;
}

/// What yw knows of the tracker beyond its actions.
#[async_trait]
pub trait TrackerStateRows: Send {
    /// What is left of the member's token's allowance, as last stored.
    async fn tracker_allowance(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Option<TokenAllowance>>;
    /// Every allowance stored for the project's members, in the order of their ids.
    async fn tracker_allowances(&mut self, project: ProjectId) -> StoreResult<Vec<TokenAllowance>>;
    /// Stores the member's allowance in place of the one stored.
    async fn put_tracker_allowance(
        &mut self,
        project: ProjectId,
        allowance: &TokenAllowance,
    ) -> StoreResult<()>;
    /// Records one write made under the member's token at `at`.
    async fn record_tracker_write(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// How many writes were made under the member's token at `since` or later.
    async fn tracker_writes_since(
        &mut self,
        project: ProjectId,
        member: MemberId,
        since: OffsetDateTime,
    ) -> StoreResult<u64>;
    /// Forgets every write of the project made before `before`; how many were forgotten.
    async fn prune_tracker_writes(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<u64>;
    /// The row last written for the item.
    async fn tracker_row(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Option<WrittenRow>>;
    /// Stores the row written for its item in place of the one stored.
    async fn put_tracker_row(&mut self, project: ProjectId, row: &WrittenRow) -> StoreResult<()>;
    /// Where the reading of `source` left off.
    async fn tracker_cursor(
        &mut self,
        project: ProjectId,
        source: &str,
    ) -> StoreResult<Option<String>>;
    /// Stores where the reading of `source` left off, at `at`, in place of the one stored.
    async fn put_tracker_cursor(
        &mut self,
        project: ProjectId,
        source: &str,
        cursor: &str,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Holds the project for `pass` until `until`, when no other run of it holds the project at
    /// `now`: none ever did, its last one ended, or its hold ran out at `now` or before. Answers
    /// whether the hold was taken.
    async fn take_tracker_lease(
        &mut self,
        project: ProjectId,
        pass: TrackerPass,
        now: OffsetDateTime,
        until: OffsetDateTime,
    ) -> StoreResult<bool>;
    /// Ends the run of `pass` over the project at `at`: its hold is let go, and `stopped` is kept
    /// as how it stopped before its end (`None` for a run that went to its end) and `unread` as
    /// what it could not read, each in place of the one stored.
    async fn end_tracker_pass(
        &mut self,
        project: ProjectId,
        pass: TrackerPass,
        at: OffsetDateTime,
        stopped: Option<&PassStop>,
        unread: &[String],
    ) -> StoreResult<()>;
    /// Where `pass` over the project stands; `None` before it first ran.
    async fn tracker_pass(
        &mut self,
        project: ProjectId,
        pass: TrackerPass,
    ) -> StoreResult<Option<PassRecord>>;
}
