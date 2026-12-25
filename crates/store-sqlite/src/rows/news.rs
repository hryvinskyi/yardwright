//! Who follows an item, and what of its news they read.

use std::collections::BTreeSet;

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{NewsRows, StoreResult};
use yw_app::records::{FollowedBy, StoredNews, WhichNews};
use yw_domain::ids::{EventId, ItemId, MemberId, ProjectId};

use super::events::event;
use crate::SqliteTx;
use crate::codec::{Fields, int, json};
use crate::error::corrupt;

/// The events that are news to the member `?2` of the project `?1`: of an item they follow, since they
/// began to, and not their own act; with `?3`, only what they have not read. The joins are read in the
/// order they are written: from the items followed, which are few, to their events, and never through
/// the whole log. The unread ones are looked for above what was read through, so a member who reads
/// their news waits for nothing older.
macro_rules! news_to_member {
    () => {
        "FROM item_followers f \
         CROSS JOIN event_items i ON i.project_id = f.project_id AND i.item_id = f.item_id \
         WHERE f.project_id = ?1 AND f.member_id = ?2 AND f.following = 1 \
           AND i.event_id > max(ifnull(f.since, 0), CASE WHEN ?3 THEN ifnull( \
             (SELECT through FROM news_read WHERE project_id = ?1 AND member_id = ?2), 0) \
             ELSE 0 END) \
           AND i.news = 1 AND i.done_by IS NOT ?2 \
           AND NOT (?3 AND EXISTS (SELECT 1 FROM news_opened o \
             WHERE o.project_id = ?1 AND o.member_id = ?2 AND o.event_id = i.event_id))"
    };
}

fn news(row: &SqliteRow) -> StoreResult<StoredNews> {
    let f = Fields::of(row, "event_items");
    let followed: Vec<ItemId> = f.json("followed")?;
    let event = event(row)?;
    let item = event
        .kind
        .items()
        .into_iter()
        .find(|item| followed.contains(item))
        .ok_or_else(|| corrupt(format!("event {} is of no item it names", event.id)))?;
    Ok(StoredNews {
        item,
        read: f.flag("read")?,
        event,
    })
}

/// The ids as a JSON list.
fn listed(events: &BTreeSet<EventId>) -> StoreResult<String> {
    let ids = events.iter().map(|id| int(id.get()));
    json(&ids.collect::<StoreResult<Vec<i64>>>()?)
}

#[async_trait]
impl NewsRows for SqliteTx {
    async fn follow(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
        by: FollowedBy,
    ) -> StoreResult<bool> {
        let statement = sqlx::query(
            "INSERT INTO item_followers (project_id, member_id, item_id, following, since) \
             VALUES (?1, ?2, ?3, 1, (SELECT MAX(id) FROM events WHERE project_id = ?1)) \
             ON CONFLICT (project_id, member_id, item_id) \
             DO UPDATE SET following = 1, since = excluded.since WHERE following = 0 AND ?4",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(int(item.get())?)
        .bind(by == FollowedBy::Hand);
        Ok(self.run(statement).await? == 1)
    }

    async fn unfollow(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO item_followers (project_id, member_id, item_id, following, since) \
             VALUES (?1, ?2, ?3, 0, NULL) \
             ON CONFLICT (project_id, member_id, item_id) \
             DO UPDATE SET following = 0, since = NULL",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(int(item.get())?);
        self.run(statement).await?;
        Ok(())
    }

    async fn follows(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<bool> {
        let statement = sqlx::query(
            "SELECT 1 FROM item_followers \
             WHERE project_id = ?1 AND member_id = ?2 AND item_id = ?3 AND following = 1",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(int(item.get())?);
        Ok(self.optional(statement).await?.is_some())
    }

    async fn news_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
        which: &WhichNews,
        limit: usize,
    ) -> StoreResult<Vec<StoredNews>> {
        let (unread, these) = match which {
            WhichNews::All => (false, None),
            WhichNews::Unread => (true, None),
            WhichNews::These(events) => (false, Some(listed(events)?)),
        };
        let statement = sqlx::query(concat!(
            "SELECT e.id, e.project_id, e.kind, e.payload, e.at, n.followed, \
                 (e.id <= ifnull((SELECT through FROM news_read \
                     WHERE project_id = ?1 AND member_id = ?2), 0) \
                   OR EXISTS (SELECT 1 FROM news_opened o \
                     WHERE o.project_id = ?1 AND o.member_id = ?2 AND o.event_id = e.id)) AS read \
             FROM (SELECT i.event_id, json_group_array(i.item_id) AS followed ",
            news_to_member!(),
            " AND (?4 IS NULL OR i.event_id IN (SELECT value FROM json_each(?4))) \
                 GROUP BY i.event_id ORDER BY i.event_id DESC LIMIT ?5) n \
             CROSS JOIN events e ON e.id = n.event_id ORDER BY e.id DESC"
        ))
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(unread)
        .bind(these)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX));
        self.all(statement).await?.iter().map(news).collect()
    }

    async fn unread_news(
        &mut self,
        project: ProjectId,
        member: MemberId,
        limit: usize,
    ) -> StoreResult<usize> {
        let statement = sqlx::query(concat!(
            "SELECT count(*) AS unread FROM (SELECT DISTINCT i.event_id ",
            news_to_member!(),
            " LIMIT ?4)"
        ))
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(true)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX));
        let row = self.one(statement).await?;
        let unread: u64 = Fields::of(&row, "event_items").number("unread")?;
        Ok(usize::try_from(unread).unwrap_or(limit))
    }

    async fn open_news(
        &mut self,
        project: ProjectId,
        member: MemberId,
        events: &BTreeSet<EventId>,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO news_opened (project_id, member_id, event_id) \
             SELECT ?1, ?2, value FROM json_each(?3) WHERE true ON CONFLICT DO NOTHING",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(listed(events)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn read_news_through(
        &mut self,
        project: ProjectId,
        member: MemberId,
        through: EventId,
    ) -> StoreResult<()> {
        let (project, member) = (int(project.get())?, int(member.get())?);
        let through = int(through.get())?;
        let reached = sqlx::query(
            "INSERT INTO news_read (project_id, member_id, through) VALUES (?1, ?2, ?3) \
             ON CONFLICT (project_id, member_id) \
             DO UPDATE SET through = max(through, excluded.through)",
        )
        .bind(project)
        .bind(member)
        .bind(through);
        self.run(reached).await?;
        let covered = sqlx::query(
            "DELETE FROM news_opened WHERE project_id = ?1 AND member_id = ?2 AND event_id <= ?3",
        )
        .bind(project)
        .bind(member)
        .bind(through);
        self.run(covered).await?;
        Ok(())
    }

    async fn forget_news_of(&mut self, project: ProjectId, member: MemberId) -> StoreResult<()> {
        let (project, member) = (int(project.get())?, int(member.get())?);
        for sql in [
            "DELETE FROM item_followers WHERE project_id = ?1 AND member_id = ?2",
            "DELETE FROM news_read WHERE project_id = ?1 AND member_id = ?2",
            "DELETE FROM news_opened WHERE project_id = ?1 AND member_id = ?2",
        ] {
            self.run(sqlx::query(sql).bind(project).bind(member))
                .await?;
        }
        Ok(())
    }
}
