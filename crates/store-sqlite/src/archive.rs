//! Projects written to files of their own and read back into another server's database.
//!
//! An export is a database of the current schema that holds one project and has a mark of its own
//! ([`is_export`]). It is written under a hidden name, private to its owner, and is one file: it
//! keeps no write-ahead log. An import works on a private copy of the file beside the server's
//! database, so the file itself is never written to and one of an older version can be migrated.
//!
//! Work on a hidden file runs in a task that owns the file. A statement SQLite has begun runs on
//! when nobody waits for it any more; the file is removed once that work has ended, so that
//! nothing is written under its name after it is gone.

mod copy;
mod mark;
pub(crate) mod tables;

use std::fs::File;
use std::future::Future;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};

use yw_app::ports::{
    ArchiveError, ArrivalTx, ArrivingProject, DepartingProject, ProjectArchives, ProjectRows,
    StoreError, StoreResult, Tx, Written,
};
use yw_app::records::ProjectRecord;
use yw_domain::ids::ProjectId;

use crate::codec::{Fields, int};
use crate::error::{corrupt, store_error};
use crate::files::{Unfinished, stands};
use crate::{MIGRATOR, SqliteStore, SqliteTx, connection};

pub(crate) use copy::quoted;
pub use mark::is_export;

/// The files projects travel in, over the database file of one server, which exists and has the
/// current schema: an export reads it and takes no lock a writer waits for, and an import writes it.
#[derive(Debug, Clone)]
pub struct SqliteArchives {
    database: PathBuf,
}

impl SqliteArchives {
    /// The archives over the database at `database`.
    pub fn new(database: &Path) -> Self {
        Self {
            database: database.to_owned(),
        }
    }
}

#[async_trait]
impl ProjectArchives for SqliteArchives {
    async fn create(&self, to: &Path) -> Result<Box<dyn DepartingProject>, ArchiveError> {
        if stands(to) {
            return Err(ArchiveError::TargetExists(to.to_owned()));
        }
        let (file, _) = Unfinished::beside(to, "exporting")
            .map_err(|error| ArchiveError::Io(to.to_owned(), error))?;
        Ok(Box::new(Departure {
            source: self.database.clone(),
            to: to.to_owned(),
            file: Progress::Started(file),
        }))
    }

    async fn open(&self, from: &Path) -> Result<Box<dyn ArrivingProject>, ArchiveError> {
        let opening = receive(from.to_owned(), self.database.clone());
        let arrival = to_the_end(from, opening).await?;
        Ok(Box::new(arrival))
    }
}

/// Runs `work` in a task of its own, which goes on to its end when nobody waits for it any more.
async fn to_the_end<T: Send + 'static>(
    file: &Path,
    work: impl Future<Output = Result<T, ArchiveError>> + Send + 'static,
) -> Result<T, ArchiveError> {
    tokio::spawn(work)
        .await
        .unwrap_or_else(|stopped| Err(ArchiveError::Io(file.to_owned(), stopped.into())))
}

/// How far an export is.
enum Progress {
    /// Its file is there and empty.
    Started(Unfinished),
    /// Its file holds the project.
    Written(Unfinished),
    /// Writing it failed or was given up.
    Failed,
}

/// An export being written from the database at `source`.
struct Departure {
    source: PathBuf,
    to: PathBuf,
    file: Progress,
}

impl Departure {
    /// The failure of a step asked for out of its turn.
    fn out_of_turn(&self, what: &str) -> ArchiveError {
        ArchiveError::Io(self.to.clone(), io::Error::other(what.to_owned()))
    }
}

#[async_trait]
impl DepartingProject for Departure {
    async fn write(&mut self, project: ProjectId) -> Result<(), ArchiveError> {
        let Progress::Started(file) = std::mem::replace(&mut self.file, Progress::Failed) else {
            return Err(self.out_of_turn("a project was written to it before"));
        };
        let (source, to) = (self.source.clone(), self.to.clone());
        let writing = async move {
            send(&source, project, &file, &to).await?;
            Ok(file)
        };
        self.file = Progress::Written(to_the_end(&self.to, writing).await?);
        Ok(())
    }

    async fn finish(self: Box<Self>) -> Result<Written, ArchiveError> {
        let Progress::Written(file) = self.file else {
            return Err(self.out_of_turn("no project was written to it"));
        };
        match file.name(&self.to) {
            Ok(bytes) => Ok(Written { bytes }),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                Err(ArchiveError::TargetExists(self.to))
            }
            Err(error) => Err(ArchiveError::Io(self.to, error)),
        }
    }
}

/// Writes `project` of the database at `source` into `file`, the export that will stand at `to`.
/// Every connection to the file is closed afterwards.
async fn send(
    source: &Path,
    project: ProjectId,
    file: &Unfinished,
    to: &Path,
) -> Result<(), ArchiveError> {
    let failed = |error: StoreError| ArchiveError::Store(to.to_owned(), error);
    migrate(file.path()).await.map_err(failed)?;
    // The file is thrown away when the copy fails, so the copy keeps its rollback journal in
    // memory; changing to it also ends the write-ahead log.
    let options = connection(file.path()).journal_mode(SqliteJournalMode::Memory);
    let pool = attached(options, source).await.map_err(failed)?;
    let sent = send_rows(&pool, project, to).await;
    pool.close().await;
    sent
}

async fn send_rows(pool: &SqlitePool, project: ProjectId, to: &Path) -> Result<(), ArchiveError> {
    let failed = |error: StoreError| ArchiveError::Store(to.to_owned(), error);
    let mut tx = SqliteTx::writing_on(pool).await.map_err(failed)?;
    if let Some(table) = tx.unclassified(copy::FROM).await.map_err(failed)? {
        return Err(ArchiveError::Unclassified { table });
    }
    tx.send_project(project).await.map_err(failed)?;
    Box::new(tx).commit().await.map_err(failed)
}

impl SqliteTx {
    /// Copies the project here from the database attached, with no mark that it moved or is to be
    /// deleted, and marks this database as an export.
    async fn send_project(&mut self, project: ProjectId) -> StoreResult<()> {
        let id = int(project.get())?;
        let stored = self
            .run(
                sqlx::query(
                    "INSERT INTO main.projects (id, slug, created_at, name, colour) \
                     SELECT id, slug, created_at, name, colour FROM moving.projects WHERE id = ?1",
                )
                .bind(id),
            )
            .await?;
        if stored == 0 {
            return Err(corrupt("the project to export is not in the database"));
        }
        self.copy_project(id, id).await?;
        let marked = format!("PRAGMA main.application_id = {}", mark::EXPORT);
        self.run(sqlx::query(sqlx::AssertSqlSafe(marked))).await?;
        Ok(())
    }
}

/// An export opened: the copy of it, and connections to the server's database that see the copy.
struct Arrival {
    project: ProjectRecord,
    pool: SqlitePool,
    copy: Unfinished,
}

#[async_trait]
impl ArrivingProject for Arrival {
    fn project(&self) -> &ProjectRecord {
        &self.project
    }

    async fn begin(&self) -> StoreResult<Box<dyn ArrivalTx>> {
        Ok(Box::new(SqliteTx::writing_on(&self.pool).await?))
    }

    async fn close(self: Box<Self>) {
        self.pool.close().await;
        drop(self.copy);
    }
}

/// Opens the export at `from` for the server whose database is at `database`.
async fn receive(from: PathBuf, database: PathBuf) -> Result<Arrival, ArchiveError> {
    let failed = |error: StoreError| ArchiveError::Store(from.clone(), error);
    let copy = copy_beside(&from, &database)?;
    let id = match look_into(copy.path()).await.map_err(failed)? {
        Content::Project(id) => id,
        Content::Newer => return Err(ArchiveError::Newer(from)),
        Content::SomethingElse => return Err(ArchiveError::NotAnExport(from)),
    };
    migrate(copy.path()).await.map_err(failed)?;
    // Without a write-ahead log the copy is one file, and reading it creates no other.
    let alone = connection(copy.path()).journal_mode(SqliteJournalMode::Delete);
    let pool = alone_on(alone).await.map_err(failed)?;
    let checked = check_copy(&pool, id, &from).await;
    pool.close().await;
    let project = checked?;
    let pool = attached(connection(&database), copy.path())
        .await
        .map_err(failed)?;
    Ok(Arrival {
        project,
        pool,
        copy,
    })
}

/// The project of the migrated copy of `from`, once every table there is one a move knows.
async fn check_copy(
    pool: &SqlitePool,
    id: ProjectId,
    from: &Path,
) -> Result<ProjectRecord, ArchiveError> {
    let failed = |error: StoreError| ArchiveError::Store(from.to_owned(), error);
    let mut tx = SqliteTx::writing_on(pool).await.map_err(failed)?;
    if let Some(table) = tx.unclassified("main").await.map_err(failed)? {
        return Err(ArchiveError::Unclassified { table });
    }
    tx.project(id)
        .await
        .map_err(failed)?
        .ok_or_else(|| ArchiveError::NotAnExport(from.to_owned()))
}

/// A private copy of the export at `from` beside the database. What is copied is the very file
/// whose mark was read.
fn copy_beside(from: &Path, database: &Path) -> Result<Unfinished, ArchiveError> {
    if !from.is_file() {
        return Err(ArchiveError::NoFile(from.to_owned()));
    }
    let unread = |error| ArchiveError::Io(from.to_owned(), error);
    let mut given = File::open(from).map_err(unread)?;
    let mut header = Vec::new();
    Read::by_ref(&mut given)
        .take(mark::HEADER)
        .read_to_end(&mut header)
        .map_err(unread)?;
    if !mark::is_marked(&header) {
        return Err(ArchiveError::NotAnExport(from.to_owned()));
    }
    let (copy, mut file) = Unfinished::beside(database, "importing")
        .map_err(|error| ArchiveError::Io(database.to_owned(), error))?;
    file.write_all(&header)
        .and_then(|()| io::copy(&mut given, &mut file))
        .map_err(|error| ArchiveError::Io(copy.path().to_owned(), error))?;
    Ok(copy)
}

/// What a file with the mark of an export holds.
enum Content {
    /// One project, in a schema this version knows.
    Project(ProjectId),
    /// Something a later version wrote.
    Newer,
    /// No project, several, or no schema of this program.
    SomethingElse,
}

/// Looks into the database at `path` as it is, before any migration.
async fn look_into(path: &Path) -> StoreResult<Content> {
    let options = SqliteConnectOptions::new().filename(path).read_only(true);
    let pool = alone_on(options).await?;
    let content = match SqliteTx::reading_on(&pool).await {
        Ok(mut tx) => tx.content().await,
        Err(error) => Err(error),
    };
    pool.close().await;
    content
}

impl SqliteTx {
    /// What the database holds. Its version is looked at first: a later one may keep its projects
    /// in another way.
    async fn content(&mut self) -> StoreResult<Content> {
        let known = self
            .all(sqlx::query(
                "SELECT name FROM sqlite_schema WHERE type = 'table' \
                 AND name IN ('projects', '_sqlx_migrations')",
            ))
            .await?;
        if known.len() != 2 {
            return Ok(Content::SomethingElse);
        }
        let row = self
            .one(sqlx::query(
                "SELECT max(version) AS version FROM _sqlx_migrations",
            ))
            .await?;
        let version = Fields::of(&row, "_sqlx_migrations").opt_int("version")?;
        if version > MIGRATOR.iter().map(|migration| migration.version).max() {
            return Ok(Content::Newer);
        }
        let projects = self
            .all(sqlx::query("SELECT id FROM projects LIMIT 2"))
            .await?;
        match &projects[..] {
            [project] => {
                let id = Fields::of(project, "projects").number("id")?;
                Ok(Content::Project(ProjectId(id)))
            }
            _ => Ok(Content::SomethingElse),
        }
    }
}

/// Brings the database at `path` to the current schema.
async fn migrate(path: &Path) -> StoreResult<()> {
    let store = SqliteStore::open(path)
        .await
        .map_err(|error| StoreError::Backend(Box::new(error)))?;
    store.close().await;
    Ok(())
}

/// One connection to a database that is there already. It stays open until the pool is closed.
async fn alone_on(options: SqliteConnectOptions) -> StoreResult<SqlitePool> {
    SqlitePoolOptions::new()
        .max_connections(1)
        .idle_timeout(None)
        .max_lifetime(None)
        .connect_with(options.create_if_missing(false))
        .await
        .map_err(store_error)
}

/// One connection to a database that is there already, with the one at `from` attached for reading
/// only: a writing transaction would take the write lock of every attached database it may write.
///
/// The pool would try again for half a minute to make a connection whose preparation fails, and
/// then say only that it timed out. So the database is attached to the pool's one connection once
/// it is open, and a failure is answered at once with its reason.
async fn attached(options: SqliteConnectOptions, from: &Path) -> StoreResult<SqlitePool> {
    let pool = alone_on(options).await?;
    let address = format!("file:{}?mode=ro", percent_encoded(from));
    let attaching = sqlx::query("ATTACH DATABASE ?1 AS ?2")
        .bind(address)
        .bind(copy::FROM)
        .execute(&pool)
        .await;
    if let Err(error) = attaching {
        pool.close().await;
        return Err(store_error(error));
    }
    Ok(pool)
}

/// A path as the address of a file takes it. Everything but letters and digits is encoded, the
/// separators too, so no part of a path is read as a host, a query or an encoded character.
fn percent_encoded(path: &Path) -> String {
    let mut encoded = String::new();
    for byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() {
            encoded.push(char::from(*byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}
