//! What builds, programs outside and reports of coverage say of the files of a view.
//!
//! Each end of what they say is a file with the facts in which its ids have their meaning. While the
//! view has other facts of the file, or none, nothing said of it holds; it holds again when the file
//! comes back.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::{Connection, params};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::TestResult;
use yw_code_model::names::{AdapterId, BuildId, RelativePath};
use yw_code_model::publication::FactsEnd;
use yw_code_model::reader::BindingSource;
use yw_code_model::snapshot::Revision;

use crate::codec::{Hash, Json, digest, json, text};
use crate::report::{Bound, Report, Witness};

/// A file that a build or a program outside looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoveredFile {
    /// Its path.
    pub path: RelativePath,
    /// The digest of the facts it had.
    pub facts: Digest,
}

/// A reference that is bound to a declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundPair {
    /// The reference.
    pub reference: FactsEnd,
    /// The declaration.
    pub target: FactsEnd,
}

/// A run of a declaration that a report saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedRun {
    /// The declaration.
    pub target: FactsEnd,
    /// The test; none when the report does not tell its tests apart.
    pub test: Option<String>,
    /// How the test ended.
    pub result: TestResult,
}

/// The rows of the files that evidence of one view speaks of.
struct BoundFiles<'a> {
    db: &'a Connection,
    view: i64,
    known: HashMap<(&'a str, Digest), i64>,
}

impl<'a> BoundFiles<'a> {
    fn new(db: &'a Connection, view: i64) -> Self {
        Self {
            db,
            view,
            known: HashMap::new(),
        }
    }

    fn id(&mut self, path: &'a RelativePath, facts: Digest) -> rusqlite::Result<i64> {
        let key = (path.as_str(), facts);
        if let Some(id) = self.known.get(&key) {
            return Ok(*id);
        }
        let file = params![self.view, path.as_str(), Hash(facts)];
        self.db
            .prepare_cached(
                "INSERT OR IGNORE INTO bound_files (view, path, facts) VALUES (?1, ?2, ?3)",
            )?
            .execute(file)?;
        let id = self
            .db
            .prepare_cached(
                "SELECT id FROM bound_files WHERE view = ?1 AND path = ?2 AND facts = ?3",
            )?
            .query_row(file, |row| row.get(0))?;
        self.known.insert(key, id);
        Ok(id)
    }
}

/// The name of a witness. A new word of the same one replaces what it said before.
fn name(source: &BindingSource) -> String {
    match source {
        BindingSource::Build { build, .. } => format!("build:{build}"),
        BindingSource::Adapter { id, .. } => format!("adapter:{id}"),
    }
}

/// The files that the artifact covered which a build is about to replace.
fn covered_before(
    db: &Connection,
    view: i64,
    name: &str,
    source: &BindingSource,
) -> rusqlite::Result<BTreeSet<String>> {
    match source {
        BindingSource::Build { .. } => {}
        // A program answers what it is asked, and has nothing that would cover a file or not.
        BindingSource::Adapter { .. } => return Ok(BTreeSet::new()),
    }
    // What the same artifact had lost is lost still.
    db.prepare_cached(
        "SELECT b.path FROM witnesses w JOIN covered c ON c.witness = w.id
                JOIN bound_files b ON b.id = c.file WHERE w.view = ?1 AND w.name = ?2
            UNION SELECT l.path FROM witnesses w JOIN lost l ON l.witness = w.id
                WHERE w.view = ?1 AND w.name = ?2 AND w.source = ?3",
    )?
    .query_map(params![view, name, Json(source)], |row| row.get(0))?
    .collect()
}

/// Replaces what a build or a program outside said, and says what of it holds now.
pub(crate) fn replace_bindings(
    db: &Connection,
    view: i64,
    source: &BindingSource,
    revision: &Revision,
    covered: &[CoveredFile],
    pairs: &[BoundPair],
) -> rusqlite::Result<Bound> {
    let name = name(source);
    let mut lost = covered_before(db, view, &name, source)?;
    db.execute(
        "DELETE FROM witnesses WHERE view = ?1 AND name = ?2",
        params![view, name],
    )?;
    db.execute(
        "INSERT INTO witnesses (view, name, source, revision) VALUES (?1, ?2, ?3, ?4)",
        params![view, name, Json(source), revision.as_str()],
    )?;
    let witness = db.last_insert_rowid();
    let mut files = BoundFiles::new(db, view);
    let mut insert = db.prepare_cached("INSERT OR IGNORE INTO covered VALUES (?1, ?2)")?;
    for CoveredFile { path, facts } in covered {
        insert.execute([witness, files.id(path, *facts)?])?;
        lost.remove(path.as_str());
    }
    let mut insert = db.prepare_cached("INSERT INTO lost VALUES (?1, ?2)")?;
    for path in lost {
        insert.execute(params![witness, path])?;
    }
    let mut insert =
        db.prepare_cached("INSERT OR IGNORE INTO bindings VALUES (?1, ?2, ?3, ?4, ?5)")?;
    for BoundPair { reference, target } in pairs {
        insert.execute(params![
            files.id(&reference.path, reference.facts)?,
            reference.local.0,
            witness,
            files.id(&target.path, target.facts)?,
            target.local.0
        ])?;
    }
    forget_unused_files(db, view)?;
    settle(db, view)?;
    Ok(Bound {
        pairs: pairs_of(db, witness)?,
        lost: lost_of(db, witness)?,
    })
}

/// How many pairs of a witness hold.
fn pairs_of(db: &Connection, witness: i64) -> rusqlite::Result<u64> {
    db.prepare_cached(
        "SELECT count(*) FROM bindings b JOIN bound_files r ON r.id = b.reference_file
                JOIN bound_files t ON t.id = b.target_file
            WHERE b.witness = ?1 AND r.file IS NOT NULL AND t.file IS NOT NULL",
    )?
    .query_row([witness], |row| row.get(0))
}

/// The files that a witness lost, as far as the view has them.
fn lost_of(db: &Connection, witness: i64) -> rusqlite::Result<Vec<RelativePath>> {
    db.prepare_cached(
        "SELECT l.path FROM lost l JOIN witnesses w ON w.id = l.witness
                JOIN files f ON f.view = w.view AND f.path = l.path
            WHERE l.witness = ?1 ORDER BY l.path",
    )?
    .query_map([witness], |row| text(row, 0))?
    .collect()
}

/// Replaces what a report saw, and gives the number of runs that hold now.
pub(crate) fn replace_observations(
    db: &Connection,
    view: i64,
    report: &Digest,
    revision: &Revision,
    runs: &[ObservedRun],
) -> rusqlite::Result<u64> {
    db.execute(
        "INSERT INTO reports (view, digest, revision) VALUES (?1, ?2, ?3)
            ON CONFLICT (view, digest) DO UPDATE SET revision = excluded.revision",
        params![view, Hash(*report), revision.as_str()],
    )?;
    let report: i64 = db.query_row(
        "SELECT id FROM reports WHERE view = ?1 AND digest = ?2",
        params![view, Hash(*report)],
        |row| row.get(0),
    )?;
    db.execute("DELETE FROM observations WHERE report = ?1", [report])?;
    let mut files = BoundFiles::new(db, view);
    let mut insert =
        db.prepare_cached("INSERT INTO observations VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
    for (place, run) in (0_u32..).zip(runs) {
        insert.execute(params![
            report,
            place,
            files.id(&run.target.path, run.target.facts)?,
            run.target.local.0,
            run.test,
            Json(run.result)
        ])?;
    }
    forget_unused_files(db, view)?;
    settle(db, view)?;
    db.query_row(
        "SELECT count(*) FROM observations o JOIN bound_files t ON t.id = o.target_file
            WHERE o.report = ?1 AND t.file IS NOT NULL",
        [report],
        |row| row.get(0),
    )
}

fn forget_unused_files(db: &Connection, view: i64) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM bound_files WHERE view = ?1
            AND NOT EXISTS (SELECT 1 FROM covered WHERE file = bound_files.id)
            AND NOT EXISTS (SELECT 1 FROM bindings WHERE reference_file = bound_files.id)
            AND NOT EXISTS (SELECT 1 FROM bindings WHERE target_file = bound_files.id)
            AND NOT EXISTS (SELECT 1 FROM observations WHERE target_file = bound_files.id)",
        [view],
    )?;
    Ok(())
}

/// Finds anew which files of the view have the facts that evidence speaks of, and says whether that
/// changed.
pub(crate) fn settle(db: &Connection, view: i64) -> rusqlite::Result<bool> {
    let changed = db.execute(
        "WITH now AS (
            SELECT b.id, f.id AS file FROM bound_files b
                LEFT JOIN facts x ON x.digest = b.facts
                    AND x.shelf = (SELECT shelf FROM views WHERE id = ?1)
                LEFT JOIN files f ON f.view = b.view AND f.path = b.path AND f.facts = x.id
                WHERE b.view = ?1)
        UPDATE bound_files SET file = now.file FROM now
            WHERE bound_files.id = now.id AND bound_files.file IS NOT now.file",
        [view],
    )?;
    Ok(changed > 0)
}

/// The artifacts of builds and the versions of programs outside that spoke of the view.
pub(crate) type Sources = (BTreeMap<BuildId, Digest>, BTreeMap<AdapterId, String>);

pub(crate) fn sources(db: &Connection, view: i64) -> rusqlite::Result<Sources> {
    let mut statement = db.prepare_cached("SELECT source FROM witnesses WHERE view = ?1")?;
    let mut rows = statement.query([view])?;
    let (mut artifacts, mut adapters) = Sources::default();
    while let Some(row) = rows.next()? {
        match json(row, 0)? {
            BindingSource::Build {
                build, artifact, ..
            } => {
                artifacts.insert(build, artifact);
            }
            BindingSource::Adapter { id, version } => {
                adapters.insert(id, version);
            }
        }
    }
    Ok((artifacts, adapters))
}

/// Those who spoke of a view, with what of it holds.
pub(crate) fn witnesses(db: &Connection, view: i64) -> rusqlite::Result<Vec<Witness>> {
    db.prepare_cached(
        "SELECT w.id, w.source, w.revision, (SELECT count(*) FROM covered c
                JOIN bound_files b ON b.id = c.file WHERE c.witness = w.id AND b.file IS NOT NULL)
            FROM witnesses w WHERE w.view = ?1 ORDER BY w.name",
    )?
    .query_map([view], |row| {
        let id = row.get(0)?;
        Ok(Witness {
            source: json(row, 1)?,
            revision: text(row, 2)?,
            files: row.get(3)?,
            pairs: pairs_of(db, id)?,
            lost: lost_of(db, id)?,
        })
    })?
    .collect()
}

/// The reports that a view was told of, with what of them holds.
pub(crate) fn reports(db: &Connection, view: i64) -> rusqlite::Result<Vec<Report>> {
    db.prepare_cached(
        "SELECT p.digest, p.revision, count(DISTINCT t.file), count(t.file) FROM reports p
                LEFT JOIN observations o ON o.report = p.id
                LEFT JOIN bound_files t ON t.id = o.target_file
            WHERE p.view = ?1 GROUP BY p.id ORDER BY p.id",
    )?
    .query_map([view], |row| {
        Ok(Report {
            digest: digest(row, 0)?,
            revision: text(row, 1)?,
            files: row.get(2)?,
            runs: row.get(3)?,
        })
    })?
    .collect()
}
