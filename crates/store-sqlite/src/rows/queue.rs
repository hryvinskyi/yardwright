//! The items of a project by rank, then id.

use async_trait::async_trait;

use yw_app::ports::{QueueRows, StoreResult};
use yw_app::records::{QueueFilter, QueuePosition, QueuedItem};
use yw_domain::ids::{ItemId, ProjectId};
use yw_domain::item::{ItemState, Priority, Rank};

use crate::SqliteTx;
use crate::codec::{Fields, int, json};
use crate::rows::items::{QUEUE, state};

#[async_trait]
impl QueueRows for SqliteTx {
    async fn queue(&mut self, project: ProjectId) -> StoreResult<Vec<QueuedItem>> {
        let statement = sqlx::query(
            "SELECT id, rank, priority, status FROM items WHERE project_id = ?1 ORDER BY rank, id",
        )
        .bind(int(project.get())?);
        self.all(statement)
            .await?
            .iter()
            .map(|row| {
                let f = Fields::of(row, "items");
                Ok(QueuedItem {
                    id: ItemId(f.number("id")?),
                    rank: f.parse("rank", Rank::parse)?,
                    priority: {
                        let number = u8::try_from(f.int("priority")?)
                            .map_err(|_| f.bad("priority", "not a priority"))?;
                        Priority::new(number).map_err(|error| f.bad("priority", error))?
                    },
                    status: f.named("status")?,
                })
            })
            .collect()
    }

    async fn items_in_queue(
        &mut self,
        project: ProjectId,
        filter: &QueueFilter,
        after: Option<&QueuePosition>,
        limit: usize,
    ) -> StoreResult<Vec<ItemState>> {
        let project = int(project.get())?;
        let stages = if filter.stages.is_empty() {
            None
        } else {
            let names: Vec<&str> = filter.stages.iter().map(|stage| stage.as_str()).collect();
            Some(json(&names)?)
        };
        let published = match &filter.published {
            Some(wanted) => Some((json(&wanted.prefixes)?, i64::from(wanted.published))),
            None => None,
        };
        let labels = match &filter.labels {
            Some(wanted) => Some((json(&wanted.any)?, i64::from(wanted.none))),
            None => None,
        };
        let statement = sqlx::query(QUEUE)
            .bind(project)
            .bind(stages)
            .bind(filter.module.as_ref().map(|m| m.as_str().to_owned()))
            .bind(filter.severity.as_ref().map(ToString::to_string))
            .bind(filter.holder.map(|member| int(member.get())).transpose()?)
            .bind(filter.held.map(i64::from))
            .bind(after.map(|place| place.rank.as_str().to_owned()))
            .bind(after.map(|place| int(place.id.get())).transpose()?)
            .bind(i64::try_from(limit).unwrap_or(i64::MAX))
            .bind(published.as_ref().map(|(prefixes, _)| prefixes.clone()))
            .bind(published.map(|(_, wanted)| wanted))
            .bind(filter.parent.map(|parent| int(parent.get())).transpose()?)
            .bind(labels.as_ref().map(|(any, _)| any.clone()))
            .bind(labels.map(|(_, none)| none));
        let rows = self.all(statement).await?;
        let mut states = Vec::with_capacity(rows.len());
        for row in &rows {
            let id = Fields::of(row, "items").int("id")?;
            let holds = self.holds_of(project, id).await?;
            let evidence = self.evidence_of(project, id).await?;
            states.push(state(row, holds, evidence)?);
        }
        Ok(states)
    }
}
