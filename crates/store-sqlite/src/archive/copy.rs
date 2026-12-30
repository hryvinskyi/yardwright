//! Copying a project's rows from one database into another. Both directions are the same copy: the
//! database written to is the connection's own, and the one read from is attached to it.

use async_trait::async_trait;

use yw_app::ports::{ArrivalTx, StoreResult};
use yw_domain::ids::ProjectId;
use yw_domain::project::ProjectSlug;

use super::tables::{Change, Handling, TABLES};
use crate::SqliteTx;
use crate::codec::{Fields, int};
use crate::error::corrupt;

/// The name the database that is read from is attached under.
pub(super) const FROM: &str = "moving";

/// A name of the schema as SQL takes it, whatever characters it has.
pub(crate) fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// A text as SQL writes it.
fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// The text of `name` as it arrives: grown by `?3` in the rows that are `told`, when it is what an
/// id is written as. A sum past the largest id is no integer any more and becomes NULL, which the
/// column has to refuse.
fn counted_on_as_text(name: &str, told: &str) -> String {
    let id = format!("CAST({name} AS INTEGER)");
    format!(
        "CASE WHEN {told} AND CAST({id} AS TEXT) = {name} \
         THEN iif(typeof({id} + ?3) = 'integer', CAST({id} + ?3 AS TEXT), NULL) \
         ELSE {name} END"
    )
}

/// The statement that copies one table: `?1` is the project's id where it leaves, `?2` where it
/// arrives, and `?3` what the ids that are counted on grow by.
struct Copy {
    sql: String,
    by: i64,
}

impl SqliteTx {
    /// The first table of the schema named that [`TABLES`] says nothing about, if there is one.
    pub(crate) async fn unclassified(&mut self, schema: &str) -> StoreResult<Option<String>> {
        let rows = self
            .all(
                sqlx::query(
                    "SELECT name FROM pragma_table_list WHERE schema = ?1 AND type <> 'shadow' \
                     AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY name",
                )
                .bind(schema.to_owned()),
            )
            .await?;
        for row in &rows {
            let name = Fields::of(row, "pragma_table_list").text("name")?;
            if !TABLES.iter().any(|(table, _)| *table == name) {
                return Ok(Some(name));
            }
        }
        Ok(None)
    }

    /// Copies the rows of the project `left` that move into the project `into`, stored here
    /// already.
    ///
    /// What each table is counted on by is read before any row is stored. Every reference between
    /// the tables is checked at the commit, so their order is free. An id that would pass the
    /// largest one is no integer any more, and a strict table refuses it.
    pub(super) async fn copy_project(&mut self, left: i64, into: i64) -> StoreResult<()> {
        let mut copies = Vec::new();
        for (table, handling) in TABLES {
            if let Handling::Carried(changes) = handling {
                copies.push(self.copy_of(table, changes).await?);
            }
        }
        for copy in copies {
            let statement = sqlx::query(sqlx::AssertSqlSafe(copy.sql))
                .bind(left)
                .bind(into)
                .bind(copy.by);
            self.run(statement).await?;
        }
        self.give_out_no_event_below_the_mark(into).await
    }

    /// The copy of a table. A table with an order of its own is copied in that order: the pieces
    /// of evidence of one moment, and the links, are read in the order they were stored.
    async fn copy_of(
        &mut self,
        table: &str,
        changes: &[(&'static str, Change)],
    ) -> StoreResult<Copy> {
        let columns = self
            .all(
                sqlx::query("SELECT name FROM pragma_table_info(?1, ?2) ORDER BY cid")
                    .bind(table.to_owned())
                    .bind(FROM),
            )
            .await?;
        let mut names = Vec::new();
        let mut values = Vec::new();
        let mut by = 0;
        for row in &columns {
            let column = Fields::of(row, "pragma_table_info").text("name")?;
            let name = quoted(&column);
            let change = changes.iter().find(|(changed, _)| *changed == column);
            let value = match change {
                _ if column == "project_id" => "?2".to_owned(),
                None => name.clone(),
                Some((_, Change::CountedOn(ids_of))) => {
                    by = self.highest_given_out(ids_of).await?;
                    format!("{name} + ?3")
                }
                Some((
                    _,
                    Change::CountedOnAsText {
                        ids_of,
                        told_by,
                        value,
                    },
                )) => {
                    by = self.highest_given_out(ids_of).await?;
                    let told = format!("{} = {}", quoted(told_by), literal(value));
                    counted_on_as_text(&name, &told)
                }
                Some((_, Change::Emptied)) => "NULL".to_owned(),
                Some((_, Change::GivenAnew)) => continue,
            };
            names.push(name);
            values.push(value);
        }
        let order = if self.keeps_its_order(table).await? {
            " ORDER BY rowid"
        } else {
            ""
        };
        let table = quoted(table);
        let sql = format!(
            "INSERT INTO main.{table} ({}) SELECT {} FROM {FROM}.{table} WHERE project_id = ?1{order}",
            names.join(", "),
            values.join(", "),
        );
        Ok(Copy { sql, by })
    }

    /// Whether the table's rows are kept in the order they were stored, not by their key.
    async fn keeps_its_order(&mut self, table: &str) -> StoreResult<bool> {
        let row = self
            .one(
                sqlx::query("SELECT wr FROM pragma_table_list WHERE schema = ?1 AND name = ?2")
                    .bind(FROM)
                    .bind(table.to_owned()),
            )
            .await?;
        Ok(Fields::of(&row, "pragma_table_list").int("wr")? == 0)
    }

    /// The highest id the table here ever gave out, 0 when it gave out none.
    async fn highest_given_out(&mut self, table: &str) -> StoreResult<i64> {
        let row = self
            .one(
                sqlx::query(
                    "SELECT ifnull(max(seq), 0) AS seq FROM main.sqlite_sequence WHERE name = ?1",
                )
                .bind(table.to_owned()),
            )
            .await?;
        Fields::of(&row, "sqlite_sequence").int("seq")
    }

    /// Raises the count of the events here to the newest event ever removed from the project, which
    /// may be above every event it still has: the next event would count as removed otherwise. The
    /// count is there even when no event was copied, since a copy into the table makes it.
    async fn give_out_no_event_below_the_mark(&mut self, project: i64) -> StoreResult<()> {
        let statement = sqlx::query(
            "UPDATE main.sqlite_sequence SET seq = max(seq, p.through) \
             FROM main.events_pruned p WHERE p.project_id = ?1 AND name = 'events'",
        )
        .bind(project);
        self.run(statement).await?;
        Ok(())
    }
}

/// A transaction on a connection with an export attached. On any other, both fail.
#[async_trait]
impl ArrivalTx for SqliteTx {
    async fn already_here(&mut self) -> StoreResult<Option<ProjectSlug>> {
        let statement = sqlx::query(
            "SELECT p.slug FROM moving.tokens arriving \
             JOIN main.tokens here ON here.hash = arriving.hash \
             JOIN main.projects p ON p.id = here.project_id ORDER BY p.id LIMIT 1",
        );
        self.optional(statement)
            .await?
            .as_ref()
            .map(|row| Fields::of(row, "projects").parse("slug", ProjectSlug::parse))
            .transpose()
    }

    async fn copy_rows(&mut self, into: ProjectId) -> StoreResult<()> {
        let row = self
            .optional(sqlx::query("SELECT id FROM moving.projects"))
            .await?
            .ok_or_else(|| corrupt("an export without a project"))?;
        let left = Fields::of(&row, "projects").int("id")?;
        self.copy_project(left, int(into.get())?).await
    }
}
