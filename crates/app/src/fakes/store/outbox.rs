//! The tracker's rows of the in-memory store: the actions, numbered in the order filed, each
//! changed only from the version it was read at; each token's allowance and the writes made under
//! it; the row last written for each item; the cursors of the tracker's readings; and the hold
//! and last end of each scheduled pass.

use std::collections::BTreeMap;

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{ActionId, ItemId, MemberId, ProjectId};
use yw_domain::tracker::{
    Action, ActionOn, ActionPayload, ActionState, ActionTarget, CommentKey, LabelEvent, LabelRun,
    NewAction, PassStop, TokenAllowance, TrackerPass, WrittenRow,
};

use super::MemoryTx;
use crate::ports::{PassRecord, StoreError, StoreResult, TrackerActionRows, TrackerStateRows};

/// Every project's tracker rows.
#[derive(Debug, Clone, Default)]
pub(super) struct OutboxState {
    last_action: u64,
    actions: BTreeMap<ActionId, (ProjectId, Action)>,
    allowances: BTreeMap<(ProjectId, MemberId), TokenAllowance>,
    writes: Vec<(ProjectId, MemberId, OffsetDateTime)>,
    rows: BTreeMap<(ProjectId, ItemId), WrittenRow>,
    cursors: BTreeMap<(ProjectId, String), (String, OffsetDateTime)>,
    passes: Vec<(ProjectId, TrackerPass, PassRecord)>,
}

impl OutboxState {
    /// The item, when it writes on one, and the author, if any, of every action.
    pub(super) fn action_references(
        &self,
    ) -> impl Iterator<Item = (ProjectId, Option<ItemId>, Option<MemberId>)> + '_ {
        self.actions
            .values()
            .map(|(project, action)| (*project, action.on.item(), action.author))
    }

    /// The member of every allowance and every write.
    pub(super) fn token_members(&self) -> impl Iterator<Item = (ProjectId, MemberId)> + '_ {
        self.allowances
            .keys()
            .copied()
            .chain(self.writes.iter().map(|(p, m, _)| (*p, *m)))
    }

    /// The item of every written row.
    pub(super) fn row_items(&self) -> impl Iterator<Item = (ProjectId, ItemId)> + '_ {
        self.rows.keys().copied()
    }

    fn of(&self, project: ProjectId) -> impl Iterator<Item = &Action> + '_ {
        self.actions
            .values()
            .filter(move |(p, _)| *p == project)
            .map(|(_, action)| action)
    }
}

#[async_trait]
impl TrackerActionRows for MemoryTx {
    async fn insert_tracker_action(
        &mut self,
        project: ProjectId,
        action: &NewAction,
    ) -> StoreResult<ActionId> {
        if let ActionPayload::AddIssueLabel(label) = &action.payload {
            let Some(item) = action
                .on
                .item()
                .filter(|_| action.author.is_some() && action.key.is_none())
            else {
                return Err(StoreError::Corrupt {
                    what: "a tracker label needs an item and author and takes no comment key"
                        .to_owned(),
                });
            };
            if self
                .tracker_issue_label(project, item, &label.run, label.event)
                .await?
                .is_some()
            {
                return Err(StoreError::Duplicate);
            }
        }
        let state = &mut self.work.outbox;
        if action.key.is_some()
            && state
                .of(project)
                .any(|known| known.key.is_some() && known.key == action.key)
        {
            return Err(StoreError::Duplicate);
        }
        state.last_action += 1;
        let id = ActionId(state.last_action);
        let stored = Action {
            id,
            on: action.on.clone(),
            key: action.key.clone(),
            author: action.author,
            payload: action.payload.clone(),
            logins: action.login.iter().cloned().collect(),
            state: action.state(),
            attempts: 0,
            not_before: None,
            last_error: None,
            result: None,
            version: 1,
            created_at: action.at,
            updated_at: action.at,
        };
        state.actions.insert(id, (project, stored));
        Ok(id)
    }

    async fn tracker_action(
        &mut self,
        project: ProjectId,
        id: ActionId,
    ) -> StoreResult<Option<Action>> {
        Ok(self
            .work
            .outbox
            .actions
            .get(&id)
            .filter(|(p, _)| *p == project)
            .map(|(_, action)| action.clone()))
    }

    async fn tracker_actions_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<Action>> {
        Ok(self
            .work
            .outbox
            .of(project)
            .filter(|action| action.on.item() == Some(item))
            .cloned()
            .collect())
    }

    async fn tracker_actions_on_target(
        &mut self,
        project: ProjectId,
        target: &ActionTarget,
    ) -> StoreResult<Vec<Action>> {
        Ok(self
            .work
            .outbox
            .of(project)
            .filter(|action| matches!(&action.on, ActionOn::Target(on) if on == target))
            .cloned()
            .collect())
    }

    async fn tracker_action_by_key(
        &mut self,
        project: ProjectId,
        key: &CommentKey,
    ) -> StoreResult<Option<Action>> {
        Ok(self
            .work
            .outbox
            .of(project)
            .find(|action| action.key.as_ref() == Some(key))
            .cloned())
    }

    async fn tracker_issue_label(
        &mut self,
        project: ProjectId,
        item: ItemId,
        run: &LabelRun,
        event: LabelEvent,
    ) -> StoreResult<Option<Action>> {
        Ok(self
            .work
            .outbox
            .of(project)
            .find(|action| {
                action.on.item() == Some(item)
                    && matches!(&action.payload,
                ActionPayload::AddIssueLabel(label) if &label.run == run && label.event == event)
            })
            .cloned())
    }

    async fn unfinished_tracker_actions_by(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<Action>> {
        Ok(self
            .work
            .outbox
            .of(project)
            .filter(|action| action.author == Some(member) && !action.state.is_finished())
            .cloned()
            .collect())
    }

    async fn unfinished_tracker_actions(&mut self, project: ProjectId) -> StoreResult<Vec<Action>> {
        Ok(self
            .work
            .outbox
            .of(project)
            .filter(|action| !action.state.is_finished())
            .cloned()
            .collect())
    }

    async fn tracker_actions_in(
        &mut self,
        project: ProjectId,
        states: &[ActionState],
    ) -> StoreResult<Vec<Action>> {
        Ok(self
            .work
            .outbox
            .of(project)
            .filter(|action| states.contains(&action.state))
            .cloned()
            .collect())
    }

    async fn tracker_action_counts(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(ActionState, u64)>> {
        let mut counts: BTreeMap<&'static str, (ActionState, u64)> = BTreeMap::new();
        for action in self.work.outbox.of(project) {
            counts
                .entry(action.state.key())
                .or_insert((action.state, 0))
                .1 += 1;
        }
        Ok(counts.into_values().collect())
    }

    async fn update_tracker_action(
        &mut self,
        project: ProjectId,
        action: &Action,
        read_at: u32,
    ) -> StoreResult<bool> {
        let Some((p, stored)) = self.work.outbox.actions.get_mut(&action.id) else {
            return Ok(false);
        };
        if *p != project || stored.version != read_at {
            return Ok(false);
        }
        *stored = action.clone();
        Ok(true)
    }
}

#[async_trait]
impl TrackerStateRows for MemoryTx {
    async fn tracker_allowance(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Option<TokenAllowance>> {
        Ok(self.work.outbox.allowances.get(&(project, member)).cloned())
    }

    async fn tracker_allowances(&mut self, project: ProjectId) -> StoreResult<Vec<TokenAllowance>> {
        Ok(self
            .work
            .outbox
            .allowances
            .iter()
            .filter(|((p, _), _)| *p == project)
            .map(|(_, allowance)| allowance.clone())
            .collect())
    }

    async fn put_tracker_allowance(
        &mut self,
        project: ProjectId,
        allowance: &TokenAllowance,
    ) -> StoreResult<()> {
        self.work
            .outbox
            .allowances
            .insert((project, allowance.member), allowance.clone());
        Ok(())
    }

    async fn record_tracker_write(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        self.work.outbox.writes.push((project, member, at));
        Ok(())
    }

    async fn tracker_writes_since(
        &mut self,
        project: ProjectId,
        member: MemberId,
        since: OffsetDateTime,
    ) -> StoreResult<u64> {
        let count = self
            .work
            .outbox
            .writes
            .iter()
            .filter(|(p, m, at)| *p == project && *m == member && *at >= since)
            .count();
        Ok(u64::try_from(count).unwrap_or(u64::MAX))
    }

    async fn prune_tracker_writes(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<u64> {
        let writes = &mut self.work.outbox.writes;
        let kept = writes.len();
        writes.retain(|(p, _, at)| *p != project || *at >= before);
        Ok(u64::try_from(kept - writes.len()).unwrap_or(u64::MAX))
    }

    async fn tracker_row(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Option<WrittenRow>> {
        Ok(self.work.outbox.rows.get(&(project, item)).cloned())
    }

    async fn put_tracker_row(&mut self, project: ProjectId, row: &WrittenRow) -> StoreResult<()> {
        self.work
            .outbox
            .rows
            .insert((project, row.item), row.clone());
        Ok(())
    }

    async fn tracker_cursor(
        &mut self,
        project: ProjectId,
        source: &str,
    ) -> StoreResult<Option<String>> {
        Ok(self
            .work
            .outbox
            .cursors
            .get(&(project, source.to_owned()))
            .map(|(cursor, _)| cursor.clone()))
    }

    async fn put_tracker_cursor(
        &mut self,
        project: ProjectId,
        source: &str,
        cursor: &str,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        self.work
            .outbox
            .cursors
            .insert((project, source.to_owned()), (cursor.to_owned(), at));
        Ok(())
    }

    async fn take_tracker_lease(
        &mut self,
        project: ProjectId,
        pass: TrackerPass,
        now: OffsetDateTime,
        until: OffsetDateTime,
    ) -> StoreResult<bool> {
        let passes = &mut self.work.outbox.passes;
        match passes
            .iter_mut()
            .find(|(p, kind, _)| *p == project && *kind == pass)
        {
            Some((_, _, record)) => {
                if record.leased_until.is_some_and(|held| now < held) {
                    return Ok(false);
                }
                record.leased_until = Some(until);
            }
            None => passes.push((
                project,
                pass,
                PassRecord {
                    leased_until: Some(until),
                    last_ended_at: None,
                    stopped: None,
                    unread: Vec::new(),
                },
            )),
        }
        Ok(true)
    }

    async fn end_tracker_pass(
        &mut self,
        project: ProjectId,
        pass: TrackerPass,
        at: OffsetDateTime,
        stopped: Option<&PassStop>,
        unread: &[String],
    ) -> StoreResult<()> {
        let ended = PassRecord {
            leased_until: None,
            last_ended_at: Some(at),
            stopped: stopped.cloned(),
            unread: unread.to_vec(),
        };
        let passes = &mut self.work.outbox.passes;
        match passes
            .iter_mut()
            .find(|(p, kind, _)| *p == project && *kind == pass)
        {
            Some((_, _, record)) => *record = ended,
            None => passes.push((project, pass, ended)),
        }
        Ok(())
    }

    async fn tracker_pass(
        &mut self,
        project: ProjectId,
        pass: TrackerPass,
    ) -> StoreResult<Option<PassRecord>> {
        Ok(self
            .work
            .outbox
            .passes
            .iter()
            .find(|(p, kind, _)| *p == project && *kind == pass)
            .map(|(_, _, record)| record.clone()))
    }
}
