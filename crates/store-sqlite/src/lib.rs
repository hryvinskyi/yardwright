//! SQLite adapter for the store port.
//!
//! One database file holds every project. The file runs in WAL mode with foreign keys on, its schema
//! comes from the migrations embedded in this crate and is brought up to date on every open, and
//! every unit of work is a transaction opened with `BEGIN IMMEDIATE`: it takes the write lock at its
//! start, so a use case decides against state no other writer changes until it commits or drops. A
//! transaction for reading is opened with `BEGIN DEFERRED` and takes no write lock.
//!
//! Every query is scoped by the project it is given. The lookups the port lets run without one are
//! the only ones that do not filter by it: a project by its id or slug, a token by its hash or by the
//! key it was asked for with, a browser session by its hash, an invitation by its secret, and the
//! pending notification link a code belongs to; and what finds work across projects: the projects
//! served here, those whose time ran out, those with claims waiting for an area, with slots in use or
//! with a confirmed notification channel, the worktree pools with a hold, whether any Telegram link
//! still waits, the notifications due to be sent, and the sweep of expired browser sessions.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

mod archive;
mod codec;
mod erasing;
mod error;
pub mod files;
mod maintenance;
mod rows;

use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use sqlx::migrate::Migrator;
use sqlx::sqlite::{
    SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions, SqliteSynchronous,
};
use sqlx::{Sqlite, Transaction};

use yw_app::ports::{Store, StoreResult, Tx};

pub use archive::{SqliteArchives, is_export};
pub use error::{MaintenanceError, OpenError};
pub use maintenance::Checkpoint;

/// How many connections the store keeps open at most.
pub const POOL_SIZE: u32 = 8;

/// How long a statement waits for another connection's lock before it fails.
pub const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// How every connection to a database of this program is made: it keeps a write-ahead log, flushes
/// each commit, checks foreign keys and waits for a lock.
fn connection(path: &Path) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(path)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Full)
        .foreign_keys(true)
        .busy_timeout(BUSY_TIMEOUT)
}

/// The store kept in one SQLite file.
#[derive(Debug, Clone)]
pub struct SqliteStore {
    pool: SqlitePool,
}

impl SqliteStore {
    /// Opens the database file at `path`, creating it when it does not exist, applies every
    /// migration it has not had yet, then runs once each step a migration left pending on the
    /// rows it found.
    ///
    /// # Errors
    /// [`OpenError::Connect`] when the file cannot be opened as a database, [`OpenError::Migrate`]
    /// when its schema or its rows cannot be brought up to date.
    pub async fn open(path: &Path) -> Result<Self, OpenError> {
        let pool = SqlitePoolOptions::new()
            .max_connections(POOL_SIZE)
            .connect_with(connection(path).create_if_missing(true))
            .await
            .map_err(|error| OpenError::Connect(Box::new(error)))?;
        MIGRATOR
            .run(&pool)
            .await
            .map_err(|error| OpenError::Migrate(Box::new(error)))?;
        let store = Self { pool };
        store
            .run_pending_steps()
            .await
            .map_err(|error| OpenError::Migrate(Box::new(error)))?;
        Ok(store)
    }

    /// Runs every step a migration left pending, each in a transaction of its own that also marks
    /// it done, so a step that fails is run again at the next open.
    async fn run_pending_steps(&self) -> StoreResult<()> {
        let pending = {
            let mut tx = SqliteTx::writing_on(&self.pool).await?;
            tx.pending_steps().await?
        };
        for name in pending {
            let mut tx = SqliteTx::writing_on(&self.pool).await?;
            tx.run_step(&name).await?;
            tx.tx.commit().await.map_err(error::store_error)?;
        }
        Ok(())
    }

    /// Waits for every transaction to end, then closes every connection.
    pub async fn close(&self) {
        self.pool.close().await;
    }
}

#[async_trait]
impl Store for SqliteStore {
    async fn begin(&self) -> StoreResult<Box<dyn Tx>> {
        Ok(Box::new(SqliteTx::writing_on(&self.pool).await?))
    }

    async fn read(&self) -> StoreResult<Box<dyn Tx>> {
        Ok(Box::new(SqliteTx::reading_on(&self.pool).await?))
    }
}

/// A transaction of the SQLite store. Dropping it uncommitted rolls it back before its connection
/// serves anyone else. One opened for reading is a deferred transaction: in the write-ahead log a
/// reader keeps the snapshot it started from while the writer goes on.
pub(crate) struct SqliteTx {
    tx: Transaction<'static, Sqlite>,
    reading: bool,
}

impl SqliteTx {
    /// A transaction that takes the write lock at its start.
    async fn writing_on(pool: &SqlitePool) -> StoreResult<Self> {
        let begun = pool.begin_with("BEGIN IMMEDIATE").await;
        let tx = begun.map_err(error::store_error)?;
        Ok(Self { tx, reading: false })
    }

    /// A transaction that takes no write lock and commits nothing.
    async fn reading_on(pool: &SqlitePool) -> StoreResult<Self> {
        let begun = pool.begin_with("BEGIN DEFERRED").await;
        let tx = begun.map_err(error::store_error)?;
        Ok(Self { tx, reading: true })
    }
}

#[async_trait]
impl Tx for SqliteTx {
    async fn commit(self: Box<Self>) -> StoreResult<()> {
        if self.reading {
            return Err(yw_app::ports::StoreError::Backend(Box::new(
                std::io::Error::other("a transaction for reading commits nothing"),
            )));
        }
        self.tx.commit().await.map_err(error::store_error)
    }
}
