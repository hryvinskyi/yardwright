//! Erasing a project whose time ran out, a part at a time.
//!
//! What is erased, and in which order, is read from the schema: a table is decided on where the move
//! of a project decides on it ([`TABLES`]), and it goes before the tables its rows refer to. So no
//! part leaves a row that names one that is gone, and each part can start again from the first table:
//! what an earlier part, or a write that was under way when the project closed, left there goes now.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_app::ports::{Erased, ProjectErasing, ProjectRows, StoreError, StoreResult, Tx};
use yw_domain::ids::ProjectId;
use yw_domain::project::Ends;

use crate::archive::quoted;
use crate::archive::tables::{Handling, TABLES};
use crate::codec::{Fields, int};
use crate::{SqliteStore, SqliteTx};

/// What one part erases at most: this many rows, a row that holds a whole file counting as
/// [`FILE_ROW`] of them.
const PART: u32 = 500;
const FILE_ROW: u32 = 50;

/// A table whose rows belong to projects.
#[derive(Debug, Default)]
struct Table {
    /// The columns a row is kept under, when the table keeps no number of its own for each row.
    key: Vec<String>,
    /// Whether a row of it holds a whole file.
    has_files: bool,
}

fn unerasable(why: String) -> StoreError {
    StoreError::Backend(Box::new(std::io::Error::other(why)))
}

/// The names in an order in which each comes before every one it refers to. `references` holds each
/// such pair, the one that refers first; it may name others too.
///
/// # Errors
/// The names that refer to one another in a circle, for which there is no such order.
fn referring_first(
    mut names: BTreeSet<String>,
    references: &[(String, String)],
) -> Result<Vec<String>, BTreeSet<String>> {
    let mut order = Vec::new();
    while !names.is_empty() {
        let named = |name: &String| {
            let mut all = references.iter();
            all.any(|(from, to)| to == name && from != to && names.contains(from))
        };
        let (still_named, free): (BTreeSet<String>, BTreeSet<String>) =
            names.iter().cloned().partition(named);
        if free.is_empty() {
            return Err(still_named);
        }
        order.extend(free);
        names = still_named;
    }
    Ok(order)
}

#[async_trait]
impl ProjectErasing for SqliteStore {
    async fn erase_some(&self, project: ProjectId, now: OffsetDateTime) -> StoreResult<Erased> {
        let statements = SqliteTx::reading_on(&self.pool).await?.erasing().await?;
        let mut tx = SqliteTx::writing_on(&self.pool).await?;
        let Some(record) = tx.project(project).await? else {
            return Ok(Erased::Done);
        };
        let Some(ends) = record.ends.filter(|ends| ends.is_over(now)) else {
            return Ok(Erased::Kept);
        };
        if ends.erasing_since.is_none() {
            let begun = Ends {
                erasing_since: Some(now),
                ..ends
            };
            tx.set_project_ends(project, Some(&begun)).await?;
        }
        let erased = tx.erase_part(project, statements).await?;
        Box::new(tx).commit().await?;
        Ok(erased)
    }
}

/// The statement that erases up to `?2` rows a project (`?1`) has in one table, and how much of a part
/// each of them takes.
struct Erasing {
    sql: String,
    weight: u32,
}

impl SqliteTx {
    /// Erases rows of the project until the part is full or none is left, and then the project.
    async fn erase_part(
        &mut self,
        project: ProjectId,
        statements: Vec<Erasing>,
    ) -> StoreResult<Erased> {
        let project = int(project.get())?;
        let mut room = PART;
        for Erasing { sql, weight } in statements {
            let most = room / weight;
            let statement = sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(project)
                .bind(most);
            let went = self.run(statement).await?;
            if went >= u64::from(most) {
                return Ok(Erased::More);
            }
            let went = u32::try_from(went).unwrap_or(most);
            room -= went * weight;
        }
        let last = sqlx::query("DELETE FROM projects WHERE id = ?1").bind(project);
        self.run(last).await?;
        Ok(Erased::Done)
    }

    /// How each table is erased, those whose rows refer to another table's before it.
    async fn erasing(&mut self) -> StoreResult<Vec<Erasing>> {
        if let Some(table) = self.unclassified("main").await? {
            return Err(unerasable(format!(
                "nothing says whose rows the table '{table}' holds, so no project is erased"
            )));
        }
        let mut tables = self.tables_of_projects().await?;
        let references = self.references().await?;
        let names = tables.keys().cloned().collect();
        let order = referring_first(names, &references).map_err(|circle| {
            unerasable(format!(
                "the tables {circle:?} refer to one another in a circle, so no project is erased"
            ))
        })?;
        let statement = |name: String| {
            let Table { key, has_files } = tables.remove(&name).unwrap_or_default();
            let table = quoted(&name);
            let key = if key.is_empty() {
                "rowid".to_owned()
            } else {
                key.join(", ")
            };
            Erasing {
                sql: format!(
                    "DELETE FROM {table} WHERE ({key}) IN \
                     (SELECT {key} FROM {table} WHERE project_id = ?1 LIMIT ?2)"
                ),
                weight: if has_files { FILE_ROW } else { 1 },
            }
        };
        Ok(order.into_iter().map(statement).collect())
    }

    /// The tables that hold rows of projects, by their names.
    async fn tables_of_projects(&mut self) -> StoreResult<BTreeMap<String, Table>> {
        let statement = sqlx::query(
            "SELECT t.name AS \"table\", c.name AS \"column\", c.type AS type, \
             t.wr AND c.pk > 0 AS keeps \
             FROM pragma_table_list t JOIN pragma_table_info(t.name) c \
             WHERE t.schema = 'main' ORDER BY t.name, c.pk",
        );
        let columns = self.all(statement).await?;
        let mut tables: BTreeMap<String, Table> = TABLES
            .iter()
            .filter(|(_, handling)| match handling {
                Handling::Carried(_) | Handling::LeftBehind => true,
                Handling::OfNoProject => false,
            })
            .map(|(name, _)| ((*name).to_owned(), Table::default()))
            .collect();
        for row in &columns {
            let f = Fields::of(row, "pragma_table_info");
            if let Some(table) = tables.get_mut(&f.text("table")?) {
                table.has_files |= f.text("type")? == "BLOB";
                if f.int("keeps")? != 0 {
                    table.key.push(quoted(&f.text("column")?));
                }
            }
        }
        Ok(tables)
    }

    /// Each table with a table its rows refer to.
    async fn references(&mut self) -> StoreResult<Vec<(String, String)>> {
        let statement = sqlx::query(
            "SELECT DISTINCT t.name AS \"from\", r.\"table\" AS \"to\" \
             FROM pragma_table_list t JOIN pragma_foreign_key_list(t.name) r \
             WHERE t.schema = 'main'",
        );
        let rows = self.all(statement).await?;
        rows.iter()
            .map(|row| {
                let f = Fields::of(row, "pragma_foreign_key_list");
                Ok((f.text("from")?, f.text("to")?))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(names: &[&str], references: &[(&str, &str)]) -> Result<String, BTreeSet<String>> {
        let names = names.iter().map(|name| (*name).to_owned()).collect();
        let references: Vec<(String, String)> = references
            .iter()
            .map(|(from, to)| ((*from).to_owned(), (*to).to_owned()))
            .collect();
        referring_first(names, &references).map(|order| order.join(" "))
    }

    #[test]
    fn what_refers_to_another_comes_first_and_a_circle_has_no_order() {
        let references = [
            ("items", "members"),
            ("claims", "items"),
            ("claims", "members"),
            ("members", "projects"),
            ("notes", "notes"),
        ];
        assert_eq!(
            order(&["claims", "items", "members", "notes"], &references).unwrap(),
            "claims notes items members"
        );
        let circle = [("a", "b"), ("b", "a"), ("c", "a")];
        let left = order(&["a", "b", "c"], &circle).unwrap_err();
        assert_eq!(Vec::from_iter(left), ["a", "b"]);
    }
}
