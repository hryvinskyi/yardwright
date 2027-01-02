//! The row traits of the store port, one module per kind of record, each a set of SQL statements
//! run inside the transaction.

/// The ids of the projects that take no changes, as a subquery. A listing that finds work across
/// projects leaves them out with `NOT IN`, which keeps the index the listing is read
/// through: SQLite would read a plain `IN` through an index that starts with the project.
macro_rules! closed_projects {
    () => {
        "(SELECT id FROM projects WHERE moved_at IS NOT NULL OR ends_at IS NOT NULL)"
    };
}

mod channels;
mod claim_threads;
mod claims;
mod deliveries;
mod dependencies;
mod documents;
mod escalations;
mod events;
mod evidence;
mod files;
mod first_steps;
mod forge;
mod grant_asks;
mod grants;
mod holds;
mod invitations;
mod item_facts;
mod item_index;
mod item_keys;
mod item_links;
mod item_states;
mod items;
mod labels;
mod members;
mod news;
mod notes;
mod notify;
mod projects;
mod proposals;
mod queue;
mod radar;
mod reports;
mod run_changes;
mod run_list;
mod run_marks;
mod run_orders;
mod run_pictures;
mod run_questions;
mod run_retention;
mod run_steps;
mod run_words;
mod runs;
mod saved_texts;
mod sessions;
mod settings;
mod slots;
mod statements;
mod store_steps;
mod subtasks;
mod threads;
mod tokens;
mod tracker_actions;
mod tracker_ingest;
mod tracker_state;
mod tracker_tokens;
mod ui_sessions;
mod wide_asks;
mod word_pictures;
mod worktrees;

use sqlx::Sqlite;
use sqlx::query::Query;
use sqlx::sqlite::{SqliteArguments, SqliteRow};

use yw_app::ports::StoreResult;

use crate::SqliteTx;
use crate::error::store_error;

/// A statement with its arguments bound.
type Statement<'q> = Query<'q, Sqlite, SqliteArguments>;

impl SqliteTx {
    /// Runs a statement that returns no rows; answers how many rows it changed.
    pub(crate) async fn run(&mut self, statement: Statement<'_>) -> StoreResult<u64> {
        statement
            .execute(&mut *self.tx)
            .await
            .map(|done| done.rows_affected())
            .map_err(store_error)
    }

    /// Every row a query returns.
    pub(crate) async fn all(&mut self, statement: Statement<'_>) -> StoreResult<Vec<SqliteRow>> {
        statement
            .fetch_all(&mut *self.tx)
            .await
            .map_err(store_error)
    }

    /// The one row a query returns, if it returns any.
    pub(crate) async fn optional(
        &mut self,
        statement: Statement<'_>,
    ) -> StoreResult<Option<SqliteRow>> {
        statement
            .fetch_optional(&mut *self.tx)
            .await
            .map_err(store_error)
    }

    /// The row a query always returns.
    pub(crate) async fn one(&mut self, statement: Statement<'_>) -> StoreResult<SqliteRow> {
        statement
            .fetch_one(&mut *self.tx)
            .await
            .map_err(store_error)
    }
}
