//! The writes waiting to be made in the outside tracker, numbered in the order they were filed and
//! each changed only from the version it was read at.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{StoreResult, TrackerActionRows};
use yw_domain::ids::{ActionId, ItemId, MemberId, ProjectId};
use yw_domain::member::{ExternalLogin, ExternalLoginError};
use yw_domain::tracker::{
    Action, ActionOn, ActionPayload, ActionState, ActionTarget, CommentKey, IssueNumber,
    LabelEvent, LabelRun, NewAction, TrackerRepo,
};

use crate::SqliteTx;
use crate::codec::{Fields, int, json, nanos, opt_nanos};

/// The columns of `tracker_actions` an action is read from by [`action`].
macro_rules! action_columns {
    () => {
        "id, item_id, target_repo, target_number, comment_key, author_id, kind, payload, login, \
         state, attempts, not_before, last_error, result, version, created_at, updated_at"
    };
}

/// The logins of an action as its column has them: one after the other, with a space between them,
/// which no login has in it.
fn logins(text: &str) -> Result<Vec<ExternalLogin>, ExternalLoginError> {
    text.split(' ').map(ExternalLogin::parse).collect()
}

/// `logins` as their column has them, which is empty for none.
fn login_column(logins: &[ExternalLogin]) -> Option<String> {
    let texts: Vec<_> = logins.iter().map(ExternalLogin::as_str).collect();
    (!texts.is_empty()).then(|| texts.join(" "))
}

fn action(row: &SqliteRow) -> StoreResult<Action> {
    let f = Fields::of(row, "tracker_actions");
    let payload: ActionPayload = f.json("payload")?;
    let kind = f.text("kind")?;
    if payload.kind().key() != kind {
        return Err(f.bad("kind", format!("{kind} beside a payload of another kind")));
    }
    let state = f.text("state")?;
    let on = match (
        f.opt_number("item_id")?,
        f.opt_parse("target_repo", TrackerRepo::parse)?,
        f.opt_number("target_number")?,
    ) {
        (Some(item), None, None) => ActionOn::Item(ItemId(item)),
        (None, Some(repo), Some(number)) => ActionOn::Target(ActionTarget {
            repo,
            number: IssueNumber::new(number).map_err(|_| f.bad("target_number", number))?,
        }),
        _ => return Err(f.bad("item_id", "neither an item nor one target")),
    };
    Ok(Action {
        id: ActionId(f.number("id")?),
        on,
        key: f.opt_parse("comment_key", CommentKey::parse)?,
        author: f.opt_number("author_id")?.map(MemberId),
        payload,
        logins: f.opt_parse("login", logins)?.unwrap_or_default(),
        state: ActionState::parse(&state).ok_or_else(|| f.bad("state", state))?,
        attempts: small(&f, "attempts")?,
        not_before: f.opt_time("not_before")?,
        last_error: f.opt_text("last_error")?,
        result: f.opt_text("result")?,
        version: small(&f, "version")?,
        created_at: f.time("created_at")?,
        updated_at: f.time("updated_at")?,
    })
}

/// The item, or the repository and number of the target, an action is kept under.
fn subject(on: &ActionOn) -> StoreResult<(Option<i64>, Option<String>, Option<i64>)> {
    Ok(match on {
        ActionOn::Item(item) => (Some(int(item.get())?), None, None),
        ActionOn::Target(target) => (
            None,
            Some(target.repo.as_str().to_owned()),
            Some(int(target.number.get())?),
        ),
    })
}

/// A count kept in a column that holds no more than a `u32`.
fn small(f: &Fields<'_>, column: &str) -> StoreResult<u32> {
    let value = f.number(column)?;
    u32::try_from(value).map_err(|_| f.bad(column, value))
}

#[async_trait]
impl TrackerActionRows for SqliteTx {
    async fn insert_tracker_action(
        &mut self,
        project: ProjectId,
        action: &NewAction,
    ) -> StoreResult<ActionId> {
        let statement = sqlx::query(
            "INSERT INTO tracker_actions (project_id, item_id, target_repo, target_number, \
             comment_key, author_id, kind, payload, login, state, attempts, not_before, \
             last_error, result, version, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, NULL, NULL, NULL, 1, ?11, ?11) \
             RETURNING id",
        );
        let (item, repo, number) = subject(&action.on)?;
        let statement = statement
            .bind(int(project.get())?)
            .bind(item)
            .bind(repo)
            .bind(number)
            .bind(action.key.as_ref().map(|key| key.as_str().to_owned()))
            .bind(action.author.map(|member| int(member.get())).transpose()?)
            .bind(action.payload.kind().key())
            .bind(json(&action.payload)?)
            .bind(action.login.as_ref().map(|login| login.as_str().to_owned()))
            .bind(action.state().key())
            .bind(nanos(action.at)?);
        let row = self.one(statement).await?;
        Ok(ActionId(Fields::of(&row, "tracker_actions").number("id")?))
    }

    async fn tracker_action(
        &mut self,
        project: ProjectId,
        id: ActionId,
    ) -> StoreResult<Option<Action>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            action_columns!(),
            " FROM tracker_actions WHERE project_id = ?1 AND id = ?2"
        ))
        .bind(int(project.get())?)
        .bind(int(id.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(action)
            .transpose()
    }

    async fn tracker_actions_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<Action>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            action_columns!(),
            " FROM tracker_actions WHERE project_id = ?1 AND item_id = ?2 ORDER BY id"
        ))
        .bind(int(project.get())?)
        .bind(int(item.get())?);
        self.all(statement).await?.iter().map(action).collect()
    }

    async fn tracker_actions_on_target(
        &mut self,
        project: ProjectId,
        target: &ActionTarget,
    ) -> StoreResult<Vec<Action>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            action_columns!(),
            " FROM tracker_actions WHERE project_id = ?1 AND target_repo = ?2 \
             AND target_number = ?3 ORDER BY id"
        ))
        .bind(int(project.get())?)
        .bind(target.repo.as_str().to_owned())
        .bind(int(target.number.get())?);
        self.all(statement).await?.iter().map(action).collect()
    }

    async fn tracker_action_by_key(
        &mut self,
        project: ProjectId,
        key: &CommentKey,
    ) -> StoreResult<Option<Action>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            action_columns!(),
            " FROM tracker_actions WHERE project_id = ?1 AND comment_key = ?2"
        ))
        .bind(int(project.get())?)
        .bind(key.as_str().to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(action)
            .transpose()
    }

    async fn tracker_issue_label(
        &mut self,
        project: ProjectId,
        item: ItemId,
        run: &LabelRun,
        event: LabelEvent,
    ) -> StoreResult<Option<Action>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            action_columns!(),
            " FROM tracker_actions WHERE project_id = ?1 AND item_id = ?2 \
             AND json_extract(payload, '$.run') = ?3 AND json_extract(payload, '$.event') = ?4 \
             AND kind = 'add_issue_label'"
        ))
        .bind(int(project.get())?)
        .bind(int(item.get())?)
        .bind(run.as_str())
        .bind(event.key());
        self.optional(statement)
            .await?
            .as_ref()
            .map(action)
            .transpose()
    }

    async fn unfinished_tracker_actions_by(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<Action>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            action_columns!(),
            " FROM tracker_actions WHERE project_id = ?1 AND author_id = ?2 \
             AND state NOT IN ('done', 'failed', 'blocked', 'cancelled') ORDER BY id"
        ))
        .bind(int(project.get())?)
        .bind(int(member.get())?);
        self.all(statement).await?.iter().map(action).collect()
    }

    async fn unfinished_tracker_actions(&mut self, project: ProjectId) -> StoreResult<Vec<Action>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            action_columns!(),
            " FROM tracker_actions WHERE project_id = ?1 \
             AND state NOT IN ('done', 'failed', 'blocked', 'cancelled') ORDER BY id"
        ))
        .bind(int(project.get())?);
        self.all(statement).await?.iter().map(action).collect()
    }

    async fn tracker_actions_in(
        &mut self,
        project: ProjectId,
        states: &[ActionState],
    ) -> StoreResult<Vec<Action>> {
        let keys: Vec<&str> = states.iter().map(|state| state.key()).collect();
        let statement = sqlx::query(concat!(
            "SELECT ",
            action_columns!(),
            " FROM tracker_actions WHERE project_id = ?1 \
             AND state IN (SELECT value FROM json_each(?2)) ORDER BY id"
        ))
        .bind(int(project.get())?)
        .bind(json(&keys)?);
        self.all(statement).await?.iter().map(action).collect()
    }

    async fn tracker_action_counts(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(ActionState, u64)>> {
        let statement = sqlx::query(
            "SELECT state, count(*) AS actions FROM tracker_actions WHERE project_id = ?1 \
             GROUP BY state ORDER BY state",
        )
        .bind(int(project.get())?);
        self.all(statement)
            .await?
            .iter()
            .map(|row| {
                let f = Fields::of(row, "tracker_actions");
                let state = f.text("state")?;
                let parsed = ActionState::parse(&state).ok_or_else(|| f.bad("state", state))?;
                Ok((parsed, f.number("actions")?))
            })
            .collect()
    }

    async fn update_tracker_action(
        &mut self,
        project: ProjectId,
        action: &Action,
        read_at: u32,
    ) -> StoreResult<bool> {
        let statement = sqlx::query(
            "UPDATE tracker_actions SET item_id = ?4, target_repo = ?5, target_number = ?6, \
             comment_key = ?7, author_id = ?8, kind = ?9, payload = ?10, login = ?11, \
             state = ?12, attempts = ?13, not_before = ?14, last_error = ?15, result = ?16, \
             version = ?17, created_at = ?18, updated_at = ?19 \
             WHERE project_id = ?1 AND id = ?2 AND version = ?3",
        );
        let (item, repo, number) = subject(&action.on)?;
        let statement = statement
            .bind(int(project.get())?)
            .bind(int(action.id.get())?)
            .bind(i64::from(read_at))
            .bind(item)
            .bind(repo)
            .bind(number)
            .bind(action.key.as_ref().map(|key| key.as_str().to_owned()))
            .bind(action.author.map(|member| int(member.get())).transpose()?)
            .bind(action.payload.kind().key())
            .bind(json(&action.payload)?)
            .bind(login_column(&action.logins))
            .bind(action.state.key())
            .bind(i64::from(action.attempts))
            .bind(opt_nanos(action.not_before)?)
            .bind(action.last_error.clone())
            .bind(action.result.clone())
            .bind(i64::from(action.version))
            .bind(nanos(action.created_at)?)
            .bind(nanos(action.updated_at)?);
        Ok(self.run(statement).await? > 0)
    }
}
