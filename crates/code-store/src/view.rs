//! The row of a view: which code it is of, and by which rules it was made.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use yw_code_model::adapter::AdapterProgram;
use yw_code_model::digest::{Digest, EncodeError, digest_of_rows};
use yw_code_model::facts::{FactsVersion, GrammarVersion};
use yw_code_model::gaps::Gap;
use yw_code_model::interfaces::InterfaceFact;
use yw_code_model::names::{BuildId, Language, RelativePath, RepositoryId};
use yw_code_model::packages::Package;
use yw_code_model::publication::{FileEntry, Manifest, PackKind};
use yw_code_model::reader::{Coverage, CoverageLevel, Programs};
use yw_code_model::snapshot::{
    Layer, ResolverVersion, Revision, SelectionVersion, Shelf, SnapshotInputs, Version,
};

use crate::codec::{Hash, Json, Text, digest, json, text};
use crate::error::StoreError;
use crate::evidence;
use crate::key::ViewKey;
use crate::report::{CoveredAt, SyncReport, ViewStatus};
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

/// The files of a view at one moment: what a program answers about that is asked about them. Whatever is
/// said of the view leaves them as they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenFiles {
    revision: Revision,
    layer: Layer,
    /// The digest of the files with their facts.
    files: Digest,
    /// The digest of the packages: a program reads the manifests too.
    packages: Digest,
}

impl View {
    /// The files that it holds now.
    pub(crate) fn seen_files(&self, db: &Connection) -> rusqlite::Result<SeenFiles> {
        Ok(SeenFiles {
            revision: self.version.revision.clone(),
            layer: self.version.layer,
            files: files_digest(db, self.id)?,
            packages: rows_digest(packages(db, self.id)?)?,
        })
    }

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
        let shelf = make_shelf(db, &key.shelf)?;
        db.execute(
            "INSERT INTO views (shelf, name, change, revision, layer, snapshot, facts_version,
                    grammars, selection, resolver, unread, last)
                VALUES (?1, ?2, 0, ?3, ?4, x'', 0, '{}', 0, 0, 0, ?5)",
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

/// The id of a shelf, which is made when there is none.
pub(crate) fn make_shelf(db: &Connection, of: &Shelf) -> rusqlite::Result<i64> {
    db.execute(
        "INSERT OR IGNORE INTO shelves (project, repository) VALUES (?1, ?2)",
        params![of.project, of.repository.as_str()],
    )?;
    shelf(db, of)?.ok_or(rusqlite::Error::QueryReturnedNoRows)
}

/// Makes a view that packs are to fill, and gives its id. It has a name that no key gives.
pub(crate) fn make_arriving(
    db: &Connection,
    shelf: i64,
    manifest: &Manifest,
) -> rusqlite::Result<i64> {
    let inputs = &manifest.inputs;
    db.execute(
        "INSERT INTO views (shelf, name, change, revision, layer, snapshot, built_at,
                facts_version, grammars, selection, resolver, unread, last, build)
            SELECT ?1, 'arriving:' || (coalesce(max(id), 0) + 1), 0, ?2, ?3, x'', ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11 FROM views",
        params![
            shelf,
            inputs.revision.as_str(),
            Json(Layer::Revision),
            manifest.built_at,
            inputs.facts.0,
            Json(&inputs.grammars),
            inputs.selection.0,
            inputs.resolver.0,
            manifest.unread,
            Json(SyncReport::default()),
            inputs.build.as_ref().map(BuildId::as_str)
        ],
    )?;
    let view = db.last_insert_rowid();
    is_asked(db, view)?;
    Ok(view)
}

/// The present moment as `asked` has it.
macro_rules! now {
    () => {
        "CAST(unixepoch('subsec') * 1000 AS INTEGER)"
    };
}
pub(crate) use now;

/// Notes that somebody asks about the view now, or begins to make it. The later one of two has the
/// greater number, even where the clock does not tell them apart or was set back.
pub(crate) fn is_asked(db: &Connection, view: i64) -> rusqlite::Result<()> {
    db.prepare_cached(concat!(
        "UPDATE views SET asked = max(",
        now!(),
        ", (SELECT max(asked) + 1 FROM views)) WHERE id = ?1"
    ))?
    .execute([view])?;
    Ok(())
}

/// Whether somebody asked about the view of another commit on its shelf later than about this view, or
/// it is not known which of them was the last.
pub(crate) fn is_overtaken(db: &Connection, view: i64) -> rusqlite::Result<bool> {
    db.prepare_cached(
        "SELECT EXISTS (SELECT 1 FROM views v JOIN views o ON o.shelf = v.shelf
            WHERE v.id = ?1 AND o.id <> v.id AND o.name GLOB 'revision:*' AND o.asked >= v.asked)",
    )?
    .query_row([view], |row| row.get(0))
}

/// The id of a shelf; none while nothing stands on it.
pub(crate) fn shelf(db: &Connection, shelf: &Shelf) -> rusqlite::Result<Option<i64>> {
    db.prepare_cached("SELECT id FROM shelves WHERE project = ?1 AND repository = ?2")?
        .query_row(params![shelf.project, shelf.repository.as_str()], |row| {
            row.get(0)
        })
        .optional()
}

/// The packages of a view.
pub(crate) fn packages(db: &Connection, view: i64) -> rusqlite::Result<Vec<Package>> {
    listed(db, view, PackKind::Packages)
}

/// The interfaces of a view.
pub(crate) fn interfaces(db: &Connection, view: i64) -> rusqlite::Result<Vec<InterfaceFact>> {
    listed(db, view, PackKind::Interfaces)
}

fn listed<T: DeserializeOwned>(
    db: &Connection,
    view: i64,
    kind: PackKind,
) -> rusqlite::Result<Vec<T>> {
    db.prepare_cached(LISTED)?
        .query_map(params![view, kind.name(), 0], |row| json(row, 0))?
        .collect()
}

/// The packages or the interfaces of a view from a place on.
pub(crate) const LISTED: &str =
    "SELECT row FROM view_rows WHERE view = ?1 AND kind = ?2 AND place >= ?3 ORDER BY place";

/// What is not known of a view and stands in the facts of no file.
pub(crate) fn gaps(db: &Connection, view: i64) -> rusqlite::Result<Vec<Gap>> {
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
                grammars = ?6, selection = ?7, resolver = ?8, unread = ?9, last = ?10, build = NULL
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
            listing.unread,
            Json(report)
        ],
    )?;
    replace_listed(db, view, PackKind::Packages, &listing.packages)?;
    db.execute("DELETE FROM view_gaps WHERE view = ?1", [view])?;
    add_gaps(db, view, &listing.gaps)
}

/// Writes gaps behind those that a view has.
pub(crate) fn add_gaps(db: &Connection, view: i64, gaps: &[Gap]) -> rusqlite::Result<()> {
    let first: u64 = db.query_row(
        "SELECT coalesce(max(place) + 1, 0) FROM view_gaps WHERE view = ?1",
        [view],
        |row| row.get(0),
    )?;
    let mut insert = db.prepare_cached("INSERT INTO view_gaps VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
    for (place, gap) in (first..).zip(gaps) {
        let (start, end) = ends(gap);
        let path = gap.path.as_ref().map(RelativePath::as_str);
        insert.execute(params![view, place, path, start, end, Json(gap)])?;
    }
    Ok(())
}

/// Writes packages or statements of interfaces behind those that a view has.
pub(crate) fn add_listed(
    db: &Connection,
    view: i64,
    kind: PackKind,
    rows: &[impl Serialize],
) -> rusqlite::Result<()> {
    let first: u64 = db.query_row(
        "SELECT coalesce(max(place) + 1, 0) FROM view_rows WHERE view = ?1 AND kind = ?2",
        params![view, kind.name()],
        |row| row.get(0),
    )?;
    let mut insert = db.prepare_cached("INSERT INTO view_rows VALUES (?1, ?2, ?3, ?4)")?;
    for (place, row) in (first..).zip(rows) {
        insert.execute(params![view, kind.name(), place, Json(row)])?;
    }
    Ok(())
}

/// Writes packages or statements of interfaces in the place of those that a view has.
pub(crate) fn replace_listed(
    db: &Connection,
    view: i64,
    kind: PackKind,
    rows: &[impl Serialize],
) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM view_rows WHERE view = ?1 AND kind = ?2",
        params![view, kind.name()],
    )?;
    add_listed(db, view, kind, rows)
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

/// How well the files of a view are covered.
pub(crate) fn coverage(db: &Connection, view: i64) -> rusqlite::Result<Coverage> {
    let mut coverage = Coverage {
        unread: db.query_row("SELECT unread FROM views WHERE id = ?1", [view], |row| {
            row.get(0)
        })?,
        ..Coverage::default()
    };
    let mut statement = db.prepare_cached(&format!(
        "SELECT language, level, count(*) FROM ({LEVELS}) GROUP BY 1, 2"
    ))?;
    let mut rows = statement.query([view])?;
    while let Some(row) = rows.next()? {
        let of = coverage.languages.entry(text(row, 0)?).or_default();
        let files: u64 = row.get(2)?;
        match level(row, 1)? {
            CoverageLevel::Syntax => of.syntax += files,
            CoverageLevel::Declared => of.declared += files,
            CoverageLevel::Semantic => of.semantic += files,
        }
    }
    Ok(coverage)
}

/// How well each file of a view is covered, in the order of the paths.
pub(crate) fn levels(db: &Connection, view: i64) -> rusqlite::Result<Vec<CoveredAt>> {
    db.prepare_cached(&format!("{LEVELS} ORDER BY f.path"))?
        .query_map([view], |row| {
            Ok(CoveredAt {
                path: text(row, 0)?,
                language: text(row, 1)?,
                level: level(row, 2)?,
            })
        })?
        .collect()
}

fn level(row: &Row<'_>, column: usize) -> rusqlite::Result<CoverageLevel> {
    Ok(match row.get(column)? {
        0_u32 => CoverageLevel::Syntax,
        1 => CoverageLevel::Declared,
        _ => CoverageLevel::Semantic,
    })
}

/// Whether each file of a view is covered by a build (2), read whole (1) or read in part (0).
const LEVELS: &str = "SELECT f.path, f.language, CASE
        WHEN EXISTS (SELECT 1 FROM bound_files b JOIN covered c ON c.file = b.id
            WHERE b.view = f.view AND b.file = f.id) THEN 2
        ELSE o.whole END AS level
    FROM files f JOIN outlines o ON o.facts = f.facts WHERE f.view = ?1";

/// The programs outside that gave facts, by the grammars of a view.
pub(crate) fn programs(grammars: &BTreeMap<Language, GrammarVersion>) -> Programs {
    let of = |(language, grammar): (&Language, _)| {
        Some((Language::clone(language), AdapterProgram::of(grammar)?))
    };
    grammars.iter().filter_map(of).collect()
}

/// Everything that the snapshot of a view depends on.
pub(crate) fn inputs(
    db: &Connection,
    view: i64,
    repository: &RepositoryId,
) -> rusqlite::Result<SnapshotInputs> {
    type Grammars = BTreeMap<Language, GrammarVersion>;
    type Rules = (Revision, u32, u32, Grammars, u32, Option<BuildId>);
    let (revision, selection, facts, grammars, resolver, build): Rules = db.query_row(
        "SELECT revision, selection, facts_version, grammars, resolver, build
            FROM views WHERE id = ?1",
        [view],
        |row| {
            Ok((
                text(row, 0)?,
                row.get(1)?,
                row.get(2)?,
                json(row, 3)?,
                row.get(4)?,
                row.get::<_, Option<Text<_>>>(5)?.map(|Text(build)| build),
            ))
        },
    )?;
    let (artifacts, mut adapters) = evidence::sources(db, view)?;
    for program in programs(&grammars).into_values() {
        let version = program.version().to_owned();
        adapters.entry(program.id().clone()).or_insert(version);
    }
    Ok(SnapshotInputs {
        repository: repository.clone(),
        revision,
        build,
        selection: SelectionVersion(selection),
        facts: FactsVersion(facts),
        grammars,
        artifacts,
        adapters,
        resolver: ResolverVersion(resolver),
        files: files_digest(db, view)?,
        packages: rows_digest(packages(db, view)?)?,
        interfaces: rows_digest(interfaces(db, view)?)?,
        evidence: evidence::said(db, view)?,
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

fn rows_digest<T: Serialize>(rows: Vec<T>) -> rusqlite::Result<Digest> {
    digest_of_rows(rows)
        .map_err(|error: EncodeError| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
}
