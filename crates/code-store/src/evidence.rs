//! What builds, programs outside and reports of coverage say of the files of a view.
//!
//! Each end of what they say is a file with the facts in which its ids have their meaning. While the
//! view has other facts of the file, or none, nothing said of it holds; it holds again when the file
//! comes back.

mod arriving;
mod said;

pub(crate) use arriving::{
    Looked, Writing, bindings, observations, witnesses as arriving_witnesses,
};
pub(crate) use said::said;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::{Connection, OptionalExtension, params};
use yw_code_model::adapter::AdapterProgram;
use yw_code_model::digest::Digest;
use yw_code_model::evidence::{Evidence, TestResult};
use yw_code_model::facts::LocalId;
use yw_code_model::names::{AdapterId, BuildId, RelativePath};
use yw_code_model::publication::{FactsEnd, Speaker};
use yw_code_model::reader::{BindingSource, BindingTarget};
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
    /// What it leads to.
    pub target: BindingTarget<FactsEnd>,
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
    Speaker::of(source).to_string()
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

/// What a new word of a witness came to.
pub(crate) struct Replaced {
    pub(crate) bound: Bound,
    /// The files whose references are bound otherwise than before.
    pub(crate) changed: BTreeSet<RelativePath>,
}

/// Replaces what a build or a program outside said, and says what of it holds now.
pub(crate) fn replace_bindings(
    db: &Connection,
    view: i64,
    source: &BindingSource,
    revision: &Revision,
    covered: &[CoveredFile],
    pairs: &[BoundPair],
) -> rusqlite::Result<Replaced> {
    let name = name(source);
    let mut lost = covered_before(db, view, &name, source)?;
    // What it said before stays until it is compared, under a name that nobody has.
    let before: Option<(i64, BindingSource)> = db
        .prepare_cached(
            "UPDATE witnesses SET name = 'before' WHERE view = ?1 AND name = ?2 RETURNING id, source",
        )?
        .query_row(params![view, name], |row| Ok((row.get(0)?, json(row, 1)?)))
        .optional()?;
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
    let of_witness = pairs
        .iter()
        .map(|pair| (witness, &pair.reference, &pair.target));
    write_pairs(db, view, &mut files, of_witness)?;
    settle(db, view)?;
    let every = match &before {
        Some((_, before)) => is_joined_otherwise(db, view, before, source)?,
        None => false,
    };
    let before = before.map(|(id, _)| id);
    let changed = changed_between(db, before, witness, every)?;
    db.execute("DELETE FROM witnesses WHERE id = ?1", [before])?;
    forget_unused_files(db, view)?;
    Ok(Replaced {
        bound: Bound {
            pairs: pairs_of(db, witness)?,
            lost: lost_of(db, witness)?,
        },
        changed,
    })
}

/// Joins pairs to those that a program outside gave before, and says what of all of them holds now. What
/// it said under another version or another mark, of another revision or of other local files, is
/// replaced.
pub(crate) fn add_bindings(
    db: &Connection,
    view: i64,
    source: &BindingSource,
    revision: &Revision,
    pairs: &[BoundPair],
) -> rusqlite::Result<Replaced> {
    let witness: Option<i64> = db
        .prepare_cached(
            "SELECT id FROM witnesses WHERE view = ?1 AND name = ?2 AND source = ?3 AND revision = ?4",
        )?
        .query_row(
            params![view, name(source), Json(source), revision.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    let Some(witness) = witness else {
        return replace_bindings(db, view, source, revision, &[], pairs);
    };
    let joined = pairs
        .iter()
        .map(|pair| (witness, &pair.reference, &pair.target));
    write_pairs(db, view, &mut BoundFiles::new(db, view), joined)?;
    settle(db, view)?;
    let changed = pairs.iter().map(|pair| pair.reference.path.clone());
    Ok(Replaced {
        bound: Bound {
            pairs: pairs_of(db, witness)?,
            lost: Vec::new(),
        },
        changed: changed.collect(),
    })
}

/// The programs outside that spoke of a view, each with the id of its witness and whether it saw local
/// files.
fn programs(db: &Connection, view: i64) -> rusqlite::Result<Vec<(i64, AdapterProgram, bool)>> {
    db.prepare_cached("SELECT id, source FROM witnesses WHERE view = ?1")?
        .query_map([view], |row| Ok((row.get(0)?, json(row, 1)?)))?
        .filter_map(|row| match row {
            Ok((id, BindingSource::Adapter { program, local })) => Some(Ok((id, program, local))),
            Ok((_, BindingSource::Build { .. })) => None,
            Err(error) => Some(Err(error)),
        })
        .collect()
}

/// The programs outside whose word where names lead stands in a view.
pub(crate) fn programs_heard(
    db: &Connection,
    view: i64,
) -> rusqlite::Result<BTreeSet<AdapterProgram>> {
    let programs = programs(db, view)?.into_iter();
    Ok(programs.map(|(_, program, _)| program).collect())
}

/// Deletes what programs outside said of local files, and all that those said which are not among the
/// allowed ones. Gives the files that hold the references they bound.
pub(crate) fn drop_void(
    db: &Connection,
    view: i64,
    allowed: Option<&[AdapterProgram]>,
) -> rusqlite::Result<BTreeSet<RelativePath>> {
    let void: Vec<i64> = programs(db, view)?
        .into_iter()
        .filter(|(_, program, local)| {
            *local || allowed.is_some_and(|allowed| !allowed.contains(program))
        })
        .map(|(id, _, _)| id)
        .collect();
    let mut files = BTreeSet::new();
    for witness in &void {
        let mut bound = db.prepare_cached(
            "SELECT DISTINCT r.path FROM bound_files r WHERE r.id IN (
                SELECT reference_file FROM bindings WHERE witness = ?1
                UNION SELECT reference_file FROM bindings_outside WHERE witness = ?1)",
        )?;
        for file in bound.query_map([witness], |row| text(row, 0))? {
            files.insert(file?);
        }
        db.execute("DELETE FROM witnesses WHERE id = ?1", [witness])?;
    }
    if !void.is_empty() {
        forget_unused_files(db, view)?;
    }
    Ok(files)
}

/// Writes pairs, each with the id of the witness whose word it is.
fn write_pairs<'a>(
    db: &'a Connection,
    view: i64,
    files: &mut BoundFiles<'a>,
    pairs: impl Iterator<Item = (i64, &'a FactsEnd, &'a BindingTarget<FactsEnd>)>,
) -> rusqlite::Result<()> {
    let mut here =
        db.prepare_cached("INSERT OR IGNORE INTO bindings VALUES (?1, ?2, ?3, ?4, ?5)")?;
    let mut name = db.prepare_cached("INSERT OR IGNORE INTO outsides VALUES (NULL, ?1, ?2)")?;
    let mut outside = db.prepare_cached(
        "INSERT OR IGNORE INTO bindings_outside
            SELECT ?1, ?2, ?3, id FROM outsides WHERE view = ?4 AND target = ?5",
    )?;
    for (witness, reference, target) in pairs {
        let file = files.id(&reference.path, reference.facts)?;
        let local = reference.local.0;
        match target {
            BindingTarget::Here(target) => {
                let to = files.id(&target.path, target.facts)?;
                here.execute(params![file, local, witness, to, target.local.0])?;
            }
            BindingTarget::Outside(target) => {
                name.execute(params![view, Json(target)])?;
                outside.execute(params![file, local, witness, view, Json(target)])?;
            }
        }
    }
    Ok(())
}

/// Whether other builds stand beside a build with its index than before. Builds with one index are one
/// witness, so that an answer is another one when they come together or part, whatever their pairs are.
fn is_joined_otherwise(
    db: &Connection,
    view: i64,
    before: &BindingSource,
    now: &BindingSource,
) -> rusqlite::Result<bool> {
    let (artifacts, _) = sources(db, view)?;
    let joined = |source: &BindingSource| match source {
        BindingSource::Build {
            build, artifact, ..
        } => artifacts
            .iter()
            .filter(|(other, index)| *other != build && *index == artifact)
            .map(|(other, _)| other)
            .collect(),
        BindingSource::Adapter { .. } => BTreeSet::new(),
    };
    Ok(joined(before) != joined(now))
}

/// The files that hold a pair of just one of two witnesses, or of any of them when `every` is set.
/// Only pairs that hold in the view count.
fn changed_between(
    db: &Connection,
    before: Option<i64>,
    now: i64,
    every: bool,
) -> rusqlite::Result<BTreeSet<RelativePath>> {
    // A witness has a pair once, so that a pair of both stands there twice.
    db.prepare_cached(
        "SELECT DISTINCT path FROM (
            SELECT r.path, b.reference, b.target_file, b.target, NULL AS outside
                FROM bindings b JOIN bound_files r ON r.id = b.reference_file
                JOIN bound_files t ON t.id = b.target_file
                WHERE b.witness IN (?1, ?2) AND r.file IS NOT NULL AND t.file IS NOT NULL
            UNION ALL SELECT r.path, b.reference, NULL, NULL, b.outside
                FROM bindings_outside b JOIN bound_files r ON r.id = b.reference_file
                WHERE b.witness IN (?1, ?2) AND r.file IS NOT NULL)
            GROUP BY path, reference, target_file, target, outside HAVING count(*) = 1 OR ?3",
    )?
    .query_map(params![before, now, every], |row| text(row, 0))?
    .collect()
}

/// How many pairs of a witness hold.
fn pairs_of(db: &Connection, witness: i64) -> rusqlite::Result<u64> {
    db.prepare_cached(
        "SELECT (SELECT count(*) FROM bindings b JOIN bound_files r ON r.id = b.reference_file
                    JOIN bound_files t ON t.id = b.target_file
                    WHERE b.witness = ?1 AND r.file IS NOT NULL AND t.file IS NOT NULL)
            + (SELECT count(*) FROM bindings_outside b JOIN bound_files r ON r.id = b.reference_file
                    WHERE b.witness = ?1 AND r.file IS NOT NULL)",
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
    let mut seen: HashMap<(i64, LocalId), u32> = HashMap::new();
    for run in runs {
        let file = files.id(&run.target.path, run.target.facts)?;
        let place = seen.entry((file, run.target.local)).or_default();
        insert.execute(params![
            report,
            file,
            run.target.local.0,
            *place,
            run.test,
            Json(run.result)
        ])?;
        *place += 1;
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
        "DELETE FROM outsides WHERE view = ?1
            AND NOT EXISTS (SELECT 1 FROM bindings_outside WHERE outside = outsides.id)",
        [view],
    )?;
    db.execute(
        "DELETE FROM bound_files WHERE view = ?1
            AND NOT EXISTS (SELECT 1 FROM covered WHERE file = bound_files.id)
            AND NOT EXISTS (SELECT 1 FROM bindings WHERE reference_file = bound_files.id)
            AND NOT EXISTS (SELECT 1 FROM bindings WHERE target_file = bound_files.id)
            AND NOT EXISTS (SELECT 1 FROM bindings_outside WHERE reference_file = bound_files.id)
            AND NOT EXISTS (SELECT 1 FROM observations WHERE target_file = bound_files.id)",
        [view],
    )?;
    Ok(())
}

/// Finds anew which files of the view have the facts that evidence speaks of. When that changed, gives
/// the files with a pair that holds no longer or holds again. The files that are others themselves are
/// not among them: nothing that was resolved in them stays anyway.
pub(crate) fn settle(
    db: &Connection,
    view: i64,
) -> rusqlite::Result<Option<BTreeSet<RelativePath>>> {
    let turned = settle_files(db, view)?;
    if turned.is_empty() {
        return Ok(None);
    }
    let mut leading = db.prepare_cached(
        "SELECT DISTINCT r.path FROM bindings b JOIN bound_files r ON r.id = b.reference_file
            WHERE b.target_file = ?1 AND r.file IS NOT NULL",
    )?;
    let mut files = BTreeSet::new();
    for target in turned {
        for file in leading.query_map([target], |row| text(row, 0))? {
            files.insert(file?);
        }
    }
    Ok(Some(files))
}

/// Finds anew which files of the view have the facts that evidence speaks of, and gives the rows of
/// those for which that changed.
pub(crate) fn settle_files(db: &Connection, view: i64) -> rusqlite::Result<Vec<i64>> {
    db.prepare_cached(
        "WITH now AS (
                SELECT b.id, f.id AS file FROM bound_files b
                    LEFT JOIN facts x ON x.digest = b.facts
                        AND x.shelf = (SELECT shelf FROM views WHERE id = ?1)
                    LEFT JOIN files f ON f.view = b.view AND f.path = b.path AND f.facts = x.id
                    WHERE b.view = ?1)
            UPDATE bound_files SET file = now.file FROM now
                WHERE bound_files.id = now.id AND bound_files.file IS NOT now.file
                RETURNING bound_files.id",
    )?
    .query_map([view], |row| row.get(0))?
    .collect()
}

/// What the present word of each witness of a view is as evidence, by the name of the witness.
pub(crate) fn present(db: &Connection, view: i64) -> rusqlite::Result<BTreeMap<String, Evidence>> {
    db.prepare_cached("SELECT source, revision FROM witnesses WHERE view = ?1")?
        .query_map([view], |row| {
            let source = json(row, 0)?;
            let revision = text(row, 1)?;
            let name = name(&source);
            let evidence = match source {
                BindingSource::Build {
                    build,
                    indexer,
                    version,
                    artifact: _,
                } => Evidence::Build {
                    build,
                    indexer,
                    version,
                    revision,
                },
                BindingSource::Adapter { program, local } => Evidence::Adapter {
                    id: program.id().clone(),
                    version: program.version().to_owned(),
                    revision,
                    local,
                },
            };
            Ok((name, evidence))
        })?
        .collect()
}

/// Puts the present word of a witness in the place of an earlier one that said the same.
pub(crate) fn renew(evidence: &mut Evidence, present: &BTreeMap<String, Evidence>) {
    let speaker = match evidence {
        Evidence::Build { build, .. } => Speaker::Build(build.clone()),
        Evidence::Adapter { id, .. } => Speaker::Adapter(id.clone()),
        Evidence::Declared { .. }
        | Evidence::Manifest { .. }
        | Evidence::Interface { .. }
        | Evidence::Coverage { .. }
        | Evidence::Name
        | Evidence::Other => return,
    };
    if let Some(now) = present.get(&speaker.to_string()) {
        evidence.clone_from(now);
    }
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
            BindingSource::Adapter { program, .. } => {
                adapters.insert(program.id().clone(), program.version().to_owned());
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
