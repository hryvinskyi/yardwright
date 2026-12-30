//! The row of a view: which code it is of, and by which rules it was made.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, params};
use yw_code_model::digest::{Digest, EncodeError, digest_of_rows};
use yw_code_model::facts::{FactsVersion, GrammarVersion};
use yw_code_model::gaps::Gap;
use yw_code_model::interfaces::InterfaceFact;
use yw_code_model::names::{Language, RelativePath, RepositoryId};
use yw_code_model::packages::Package;
use yw_code_model::publication::FileEntry;
use yw_code_model::snapshot::{
    ResolverVersion, Revision, SelectionVersion, Shelf, SnapshotInputs, Version,
};

use crate::codec::{Hash, Json, digest, json, text};
use crate::error::StoreError;
use crate::evidence;
use crate::key::ViewKey;
use crate::report::{SyncReport, ViewStatus};
use crate::rows::ends;
use crate::source::{Listing, Versions};

/// A view as it stands in the database.
#[derive(Debug, Clone)]
pub(crate) struct View {
    pub(crate) id: i64,
    pub(crate) shelf: i64,
    /// Another number after every write.
    pub(crate) change: i64,
    pub(crate) version: Version,
    pub(crate) versions: Versions,
    pub(crate) selection: SelectionVersion,
    pub(crate) resolver: ResolverVersion,
    pub(crate) unread: u64,
    pub(crate) last: SyncReport,
}

impl View {
    /// The view of a key; none when it is not kept.
    pub(crate) fn find(db: &Connection, key: &ViewKey) -> rusqlite::Result<Option<Self>> {
        db.prepare_cached(
            "SELECT v.id, v.shelf, v.change, v.revision, v.layer, v.snapshot, v.built_at,
                    v.facts_version, v.grammars, v.selection, v.resolver, v.unread, v.last
                FROM shelves s JOIN views v ON v.shelf = s.id
                WHERE s.project = ?1 AND s.repository = ?2 AND v.name = ?3",
        )?
        .query_row(
            params![
                key.shelf.project,
                key.shelf.repository.as_str(),
                key.name.to_string()
            ],
            |row| {
                Ok(Self {
                    id: row.get(0)?,
                    shelf: row.get(1)?,
                    change: row.get(2)?,
                    version: Version {
                        repository: key.shelf.repository.clone(),
                        revision: text(row, 3)?,
                        layer: json(row, 4)?,
                        snapshot: digest(row, 5)?,
                        built_at: row.get(6)?,
                    },
                    versions: Versions {
                        facts: FactsVersion(row.get(7)?),
                        grammars: json(row, 8)?,
                    },
                    selection: SelectionVersion(row.get(9)?),
                    resolver: ResolverVersion(row.get(10)?),
                    unread: row.get(11)?,
                    last: json(row, 12)?,
                })
            },
        )
        .optional()
    }

    /// The view of a key.
    pub(crate) fn get(db: &Connection, key: &ViewKey) -> Result<Self, StoreError> {
        Self::find(db, key)?.ok_or(StoreError::NoView)
    }

    /// Makes a view without files, and gives its id and that of its shelf. What it is of is written by
    /// [`write_listing`].
    pub(crate) fn make(
        db: &Connection,
        key: &ViewKey,
        listing: &Listing,
    ) -> rusqlite::Result<(i64, i64)> {
        db.execute(
            "INSERT OR IGNORE INTO shelves (project, repository) VALUES (?1, ?2)",
            params![key.shelf.project, key.shelf.repository.as_str()],
        )?;
        let shelf = shelf(db, &key.shelf)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        db.execute(
            "INSERT INTO views (shelf, name, change, revision, layer, snapshot, facts_version,
                    grammars, selection, resolver, packages, interfaces, unread, last)
                VALUES (?1, ?2, 0, ?3, ?4, x'', 0, '{}', 0, 0, '[]', '[]', 0, ?5)",
            params![
                shelf,
                key.name.to_string(),
                listing.revision.as_str(),
                Json(listing.layer),
                Json(SyncReport::default())
            ],
        )?;
        Ok((db.last_insert_rowid(), shelf))
    }

    /// Whether a listing says the same of the view as a whole, its files left aside.
    pub(crate) fn is_of(&self, db: &Connection, listing: &Listing) -> rusqlite::Result<bool> {
        Ok(self.version.revision == listing.revision
            && self.version.layer == listing.layer
            && self.selection == listing.selection
            && self.unread == listing.unread
            && packages(db, self.id)? == listing.packages
            && gaps(db, self.id)? == listing.gaps)
    }

    /// Everything that is told of the view.
    pub(crate) fn status(self, db: &Connection) -> rusqlite::Result<ViewStatus> {
        let inputs = inputs(db, self.id, &self.version.repository)?;
        let files = db.query_row(
            "SELECT count(*) FROM files WHERE view = ?1",
            [self.id],
            |row| row.get(0),
        )?;
        let bytes = db.query_row(
            "SELECT page_size * page_count FROM pragma_page_size, pragma_page_count",
            [],
            |row| row.get(0),
        )?;
        Ok(ViewStatus {
            version: self.version,
            inputs,
            files,
            last: self.last,
            witnesses: evidence::witnesses(db, self.id)?,
            reports: evidence::reports(db, self.id)?,
            bytes,
        })
    }
}

/// The id of a shelf; none while no view stands on it.
pub(crate) fn shelf(db: &Connection, shelf: &Shelf) -> rusqlite::Result<Option<i64>> {
    db.prepare_cached("SELECT id FROM shelves WHERE project = ?1 AND repository = ?2")?
        .query_row(params![shelf.project, shelf.repository.as_str()], |row| {
            row.get(0)
        })
        .optional()
}

/// The packages of a view.
pub(crate) fn packages(db: &Connection, view: i64) -> rusqlite::Result<Vec<Package>> {
    db.prepare_cached("SELECT packages FROM views WHERE id = ?1")?
        .query_row([view], |row| json(row, 0))
}

/// The interfaces of a view.
pub(crate) fn interfaces(db: &Connection, view: i64) -> rusqlite::Result<Vec<InterfaceFact>> {
    db.prepare_cached("SELECT interfaces FROM views WHERE id = ?1")?
        .query_row([view], |row| json(row, 0))
}

fn gaps(db: &Connection, view: i64) -> rusqlite::Result<Vec<Gap>> {
    db.prepare_cached("SELECT gap FROM view_gaps WHERE view = ?1 ORDER BY place")?
        .query_map([view], |row| json(row, 0))?
        .collect()
}

/// Writes what a listing says of the view as a whole, and by which rules its facts were made.
pub(crate) fn write_listing(
    db: &Connection,
    view: i64,
    listing: &Listing,
    versions: &Versions,
    report: &SyncReport,
) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE views SET revision = ?2, layer = ?3, built_at = ?4, facts_version = ?5,
                grammars = ?6, selection = ?7, resolver = ?8, packages = ?9, unread = ?10, last = ?11
            WHERE id = ?1",
        params![
            view,
            listing.revision.as_str(),
            Json(listing.layer),
            listing.at,
            versions.facts.0,
            Json(&versions.grammars),
            listing.selection.0,
            ResolverVersion::CURRENT.0,
            Json(&listing.packages),
            listing.unread,
            Json(report)
        ],
    )?;
    db.execute("DELETE FROM view_gaps WHERE view = ?1", [view])?;
    let mut insert = db.prepare_cached("INSERT INTO view_gaps VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
    for (place, gap) in (0_u32..).zip(&listing.gaps) {
        let (start, end) = ends(gap);
        let path = gap.path.as_ref().map(RelativePath::as_str);
        insert.execute(params![view, place, path, start, end, Json(gap)])?;
    }
    Ok(())
}

/// Writes what documents say of interfaces.
pub(crate) fn write_interfaces(
    db: &Connection,
    view: i64,
    interfaces: &[InterfaceFact],
) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE views SET interfaces = ?2 WHERE id = ?1",
        params![view, Json(interfaces)],
    )?;
    Ok(())
}

/// Ends a write: the view is another state, and its snapshot has the identity of what it holds now.
pub(crate) fn seal(db: &Connection, view: i64, repository: &RepositoryId) -> rusqlite::Result<()> {
    let snapshot = inputs(db, view, repository)?.identity();
    db.execute(
        "UPDATE views SET change = change + 1, snapshot = ?2 WHERE id = ?1",
        params![view, Hash(snapshot)],
    )?;
    Ok(())
}

/// Everything that the snapshot of a view depends on.
fn inputs(
    db: &Connection,
    view: i64,
    repository: &RepositoryId,
) -> rusqlite::Result<SnapshotInputs> {
    type Rules = (Revision, u32, u32, BTreeMap<Language, GrammarVersion>, u32);
    let (revision, selection, facts, grammars, resolver): Rules = db.query_row(
        "SELECT revision, selection, facts_version, grammars, resolver FROM views WHERE id = ?1",
        [view],
        |row| {
            Ok((
                text(row, 0)?,
                row.get(1)?,
                row.get(2)?,
                json(row, 3)?,
                row.get(4)?,
            ))
        },
    )?;
    let (artifacts, adapters) = evidence::sources(db, view)?;
    Ok(SnapshotInputs {
        repository: repository.clone(),
        revision,
        build: None,
        selection: SelectionVersion(selection),
        facts: FactsVersion(facts),
        grammars,
        artifacts,
        adapters,
        resolver: ResolverVersion(resolver),
        files: files_digest(db, view)?,
        packages: rows_digest(packages(db, view)?)?,
        interfaces: rows_digest(interfaces(db, view)?)?,
    })
}

fn files_digest(db: &Connection, view: i64) -> rusqlite::Result<Digest> {
    let files = db
        .prepare_cached(
            "SELECT f.path, f.content, x.digest, f.language, f.size
                FROM files f JOIN facts x ON x.id = f.facts WHERE f.view = ?1",
        )?
        .query_map([view], |row| {
            Ok(FileEntry {
                path: text(row, 0)?,
                content: digest(row, 1)?,
                facts: digest(row, 2)?,
                language: text(row, 3)?,
                size: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows_digest(files)
}

fn rows_digest<T: serde::Serialize>(rows: Vec<T>) -> rusqlite::Result<Digest> {
    digest_of_rows(rows)
        .map_err(|error: EncodeError| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
}
