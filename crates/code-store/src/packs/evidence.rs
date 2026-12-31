//! What builds, programs outside and reports said, as rows that are sent. Only what holds in the view is
//! sent. The rows are in an order that is the same in every store.

use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};
use yw_code_model::digest::Digest;
use yw_code_model::facts::LocalId;
use yw_code_model::names::RelativePath;
use yw_code_model::publication::{
    BindingRow, CoveredEntry, EndMark, FactsEnd, ObservationRow, WitnessMark, WitnessRow,
};
use yw_code_model::reader::BindingTarget;

use super::Filling;
use crate::codec::{Hash, digest, json, text};
use crate::error::StoreError;

/// How many files of a witness stand in one row. Even with the longest paths a pack holds them.
const COVERED_IN_A_ROW: usize = 256;

const WITNESSES: &str = "SELECT name, id, source, revision FROM witnesses
    WHERE view = ?1 AND name >= ?2 ORDER BY name";

const COVERED: &str = "SELECT b.path, b.facts
    FROM bound_files b CROSS JOIN covered c ON c.witness = ?2 AND c.file = b.id
    WHERE b.view = ?1 AND b.path > ?3 AND b.file IS NOT NULL ORDER BY b.path";

/// Everybody who spoke of a view, with the files of it that they looked at.
pub(super) fn witnesses(
    db: &Connection,
    view: i64,
    last: Option<&WitnessMark>,
) -> Result<Vec<WitnessRow>, StoreError> {
    let last = last.map(|last| (last.speaker.to_string(), &last.path));
    let from = last.as_ref().map_or("", |(name, _)| name);
    let mut covered = db.prepare_cached(COVERED)?;
    let mut all = db.prepare_cached(WITNESSES)?;
    let mut all = all.query(params![view, from])?;
    let mut filling = Filling::default();
    while let Some(row) = all.next()? {
        let name: String = row.get(0)?;
        let begun = last.as_ref().filter(|(last, _)| *last == name);
        let behind = begun.and_then(|(_, path)| path.as_ref());
        let behind = behind.map_or("", RelativePath::as_str);
        let id: i64 = row.get(1)?;
        let mut is_told = begun.is_some();
        let mut files = covered.query_map(params![view, id, behind], |row| {
            Ok(CoveredEntry {
                path: text(row, 0)?,
                facts: digest(row, 1)?,
            })
        })?;
        loop {
            let files = files
                .by_ref()
                .take(COVERED_IN_A_ROW)
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if files.is_empty() && is_told {
                break;
            }
            is_told = true;
            let row = WitnessRow {
                source: json(row, 2)?,
                revision: text(row, 3)?,
                files,
            };
            if filling.add(row)?.is_some() {
                return Ok(filling.rows);
            }
        }
    }
    Ok(filling.rows)
}

/// A file of the view that evidence speaks of.
struct Bound {
    id: i64,
    path: RelativePath,
    facts: Digest,
}

const BOUND: &str = "SELECT id, path, facts FROM bound_files
    WHERE view = ?1 AND path >= ?2 AND file IS NOT NULL ORDER BY path";

fn bound(row: &Row<'_>) -> rusqlite::Result<Bound> {
    Ok(Bound {
        id: row.get(0)?,
        path: text(row, 1)?,
        facts: digest(row, 2)?,
    })
}

impl Bound {
    fn end(&self, local: u32) -> FactsEnd {
        FactsEnd {
            path: self.path.clone(),
            facts: self.facts,
            local: LocalId(local),
        }
    }

    /// The end in this file to go on from, and how many rows of it were sent.
    fn from(&self, last: Option<&EndMark>) -> (u32, u32) {
        last.filter(|last| last.path == self.path)
            .map_or((0, 0), |last| (last.local.0, last.rows))
    }
}

/// The bindings of a file from a reference on. A reference has few, and those of it that were sent are
/// read over.
const BINDINGS: &str = "SELECT b.reference AS local, w.name AS witness, t.path AS target_path,
            b.target AS target, NULL AS outside, t.facts, w.source, w.revision
        FROM bindings b CROSS JOIN bound_files t ON t.id = b.target_file
            CROSS JOIN witnesses w ON w.id = b.witness
        WHERE b.reference_file = ?1 AND b.reference >= ?2 AND t.file IS NOT NULL
    UNION ALL SELECT b.reference, w.name, NULL, NULL, o.target, NULL, w.source, w.revision
        FROM bindings_outside b CROSS JOIN outsides o ON o.id = b.outside
            CROSS JOIN witnesses w ON w.id = b.witness
        WHERE b.reference_file = ?1 AND b.reference >= ?2
    ORDER BY local, witness, target_path, target, outside LIMIT -1 OFFSET ?3";

pub(super) fn bindings(
    db: &Connection,
    view: i64,
    last: Option<&EndMark>,
) -> Result<Vec<BindingRow>, StoreError> {
    let from = last.map_or("", |last| last.path.as_str());
    let mut files = db.prepare_cached(BOUND)?;
    let mut of_file = db.prepare_cached(BINDINGS)?;
    let mut filling = Filling::default();
    for file in files.query_map(params![view, from], bound)? {
        let file = file?;
        let (local, sent) = file.from(last);
        let rows = of_file.query_map(params![file.id, local, sent], |row| {
            let is_outside = row.get_ref(4)?.data_type() != Type::Null;
            Ok(BindingRow {
                reference: file.end(row.get(0)?),
                target: if is_outside {
                    BindingTarget::Outside(json(row, 4)?)
                } else {
                    BindingTarget::Here(FactsEnd {
                        path: text(row, 2)?,
                        facts: digest(row, 5)?,
                        local: LocalId(row.get(3)?),
                    })
                },
                source: json(row, 6)?,
                revision: text(row, 7)?,
            })
        })?;
        for row in rows {
            if filling.add(row?)?.is_some() {
                return Ok(filling.rows);
            }
        }
    }
    Ok(filling.rows)
}

const REPORTS: &str = "SELECT id, digest, revision FROM reports WHERE view = ?1 AND id >= ?2
    ORDER BY id";

/// What a report saw in a file. The places of one declaration have no hole, so that the number of its
/// rows that were sent is the next place.
const OBSERVATIONS: &str = "SELECT target, test, result FROM observations
    WHERE report = ?1 AND target_file = ?2 AND (target, place) >= (?3, ?4) ORDER BY target, place";

pub(super) fn observations(
    db: &Connection,
    view: i64,
    last: Option<&(Digest, EndMark)>,
) -> Result<Vec<ObservationRow>, StoreError> {
    // The reports go on in the order in which the view was told of them.
    let first: i64 = match last {
        Some((report, _)) => db
            .prepare_cached("SELECT id FROM reports WHERE view = ?1 AND digest = ?2")?
            .query_row(params![view, Hash(*report)], |row| row.get(0))
            .optional()?
            .ok_or(StoreError::Cursor)?,
        None => 0,
    };
    let mut reports = db.prepare_cached(REPORTS)?;
    let mut files = db.prepare_cached(BOUND)?;
    let mut of_file = db.prepare_cached(OBSERVATIONS)?;
    let mut filling = Filling::default();
    let mut reports = reports.query(params![view, first])?;
    while let Some(row) = reports.next()? {
        let id: i64 = row.get(0)?;
        let last = last.filter(|_| id == first).map(|(_, mark)| mark);
        let from = last.map_or("", |last| last.path.as_str());
        for file in files.query_map(params![view, from], bound)? {
            let file = file?;
            let (local, sent) = file.from(last);
            let runs = of_file.query_map(params![id, file.id, local, sent], |run| {
                Ok(ObservationRow {
                    target: file.end(run.get(0)?),
                    test: run.get(1)?,
                    result: json(run, 2)?,
                    report: digest(row, 1)?,
                    revision: text(row, 2)?,
                })
            })?;
            for run in runs {
                if filling.add(run?)?.is_some() {
                    return Ok(filling.rows);
                }
            }
        }
    }
    Ok(filling.rows)
}
