//! The packs of a view, by which it is published, exported and taken into another store.

use std::collections::BTreeMap;
use std::mem;

use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, ToSql, params};
use serde::Serialize;
use yw_code_model::digest::Digest;
use yw_code_model::facts::{CanonicalFacts, LocalId};
use yw_code_model::publication::{
    BindingRow, CoveredEntry, FactsEnd, FileEntry, Fill, Manifest, ObservationRow, Pack,
    PackCursor, PackKind, PackRows, PackSummary, TextPart, WitnessRow,
};
use yw_code_model::reader::{BindingSource, BindingTarget};
use yw_code_model::snapshot::Revision;

use crate::codec::{Hash, digest, json, text};
use crate::error::StoreError;
use crate::key::ViewKey;
use crate::packed::{MOST_TEXT_BYTES, unpack};
use crate::store::Store;
use crate::view::{self, View};

/// How many files of a witness stand in one row. Even with the longest paths a pack holds them.
const COVERED_IN_A_ROW: usize = 256;

impl Store {
    /// What a view consists of, with a summary of the packs that [`Store::packs_of`] gives of it.
    ///
    /// # Errors
    /// [`StoreError::NoView`] when there is no such view, and others when it cannot be read or sent.
    pub fn manifest(&self, key: &ViewKey) -> Result<Manifest, StoreError> {
        let mut db = self.connect()?;
        let reading = db.transaction()?;
        let view = View::get(&reading, key)?;
        let mut packs = BTreeMap::new();
        for kind in PackKind::PROMISED {
            let mut sent = Vec::new();
            let mut after = None;
            while let Some(pack) = next(&reading, &view, kind, after)? {
                after = PackCursor::behind(after.as_ref(), &pack);
                let rows = u64::try_from(pack.rows.len()).unwrap_or(u64::MAX);
                sent.push((Digest::of(pack.encode()?.as_bytes()), rows));
            }
            if !sent.is_empty() {
                packs.insert(kind, PackSummary::of(sent));
            }
        }
        Ok(Manifest {
            inputs: view::inputs(&reading, view.id, &view.version.repository)?,
            packs,
            unread: view.unread,
            built_at: view.version.built_at,
            texts: reading
                .prepare("SELECT 1 FROM named WHERE view = ?1 AND kind = 'texts'")?
                .exists([view.id])?,
        })
    }

    /// The pack of a kind behind the text of a [`PackCursor`], the first one without it; none when there
    /// are no more. What builds and reports say of files that the view has no longer is left out.
    ///
    /// The packs belong together only as long as the view is not written.
    ///
    /// # Errors
    /// [`StoreError::Cursor`] when the text is not one, [`StoreError::NoView`] when there is no such
    /// view, and others when it cannot be read or sent.
    pub fn packs_of(
        &self,
        key: &ViewKey,
        kind: PackKind,
        after: Option<&str>,
    ) -> Result<Option<Pack>, StoreError> {
        let after = match after {
            Some(text) => Some(PackCursor::read(kind, text).ok_or(StoreError::Cursor)?),
            None => None,
        };
        let mut db = self.connect()?;
        let reading = db.transaction()?;
        let view = View::get(&reading, key)?;
        next(&reading, &view, kind, after)
    }

    /// Those of these facts that the view holds, in packs.
    ///
    /// # Errors
    /// [`StoreError::NoView`] when there is no such view, and others when it cannot be read or sent.
    pub fn facts_for(&self, key: &ViewKey, asked: &[Digest]) -> Result<Vec<Pack>, StoreError> {
        let mut db = self.connect()?;
        let reading = db.transaction()?;
        let view = View::get(&reading, key)?;
        let mut packs = Vec::new();
        let mut filling = Filling::default();
        for facts in asked {
            let deflated: Option<Vec<u8>> = reading
                .prepare_cached(THE_FACTS)?
                .query_row(params![view.id, view.shelf, Hash(*facts)], |row| row.get(0))
                .optional()?;
            let Some(deflated) = deflated else { continue };
            for part in canonical(&deflated)?.parts() {
                if let Some(part) = filling.add(part)? {
                    packs.push(mem::take(&mut filling).rows);
                    filling.add(part)?;
                }
            }
        }
        if !filling.rows.is_empty() {
            packs.push(filling.rows);
        }
        let pack = |rows| Pack {
            place: 0,
            rows: PackRows::Facts(rows),
        };
        Ok(packs.into_iter().map(pack).collect())
    }
}

/// The rows of a pack that is being made.
struct Filling<T> {
    rows: Vec<T>,
    fill: Fill,
}

impl<T> Default for Filling<T> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            fill: Fill::default(),
        }
    }
}

impl<T: Serialize> Filling<T> {
    /// Adds a row, or gives it back when the pack is full.
    fn add(&mut self, row: T) -> Result<Option<T>, StoreError> {
        if !self.fill.takes(&row)? {
            return Ok(Some(row));
        }
        self.rows.push(row);
        Ok(None)
    }

    /// Adds rows until the pack is full.
    fn all(rows: impl IntoIterator<Item = rusqlite::Result<T>>) -> Result<Vec<T>, StoreError> {
        let mut filling = Self::default();
        for row in rows {
            if filling.add(row?)?.is_some() {
                break;
            }
        }
        Ok(filling.rows)
    }
}

/// The pack behind a cursor.
fn next(
    db: &Connection,
    view: &View,
    kind: PackKind,
    after: Option<PackCursor>,
) -> Result<Option<Pack>, StoreError> {
    let (place, skipped) = match after {
        Some(PackCursor::List { place, rows }) => (place, rows),
        Some(PackCursor::Asked { .. }) | None => (0, 0),
    };
    let skipped = u32::try_from(skipped).map_err(|_| StoreError::Cursor)?;
    let list = params![view.id, skipped];
    let skipped = usize::try_from(skipped).map_err(|_| StoreError::Cursor)?;
    let rows = match kind {
        PackKind::Files => PackRows::Files(rows(db, FILES, list, file)?),
        PackKind::Packages => {
            let packages = view::packages(db, view.id)?.into_iter().skip(skipped);
            PackRows::Packages(Filling::all(packages.map(Ok))?)
        }
        PackKind::Interfaces => {
            let interfaces = view::interfaces(db, view.id)?.into_iter().skip(skipped);
            PackRows::Interfaces(Filling::all(interfaces.map(Ok))?)
        }
        PackKind::Gaps => PackRows::Gaps(rows(db, GAPS, list, |row| json(row, 0))?),
        PackKind::Witnesses => {
            let rows = witnesses(db, view.id)?.into_iter().skip(skipped);
            PackRows::Witnesses(Filling::all(rows.map(Ok))?)
        }
        PackKind::Bindings => PackRows::Bindings(rows(db, BINDINGS, list, binding)?),
        PackKind::Observations => {
            PackRows::Observations(rows(db, OBSERVATIONS, list, observation)?)
        }
        PackKind::Facts => PackRows::Facts(parts(db, view, FACTS, after, |deflated| {
            Ok(numbered(canonical(deflated)?.parts(), |part| part.part))
        })?),
        PackKind::Texts => PackRows::Texts(parts(db, view, TEXTS, after, |deflated| {
            let text = unpack(deflated, MOST_TEXT_BYTES)?;
            Ok(numbered(TextPart::cut(&text), |part| part.part))
        })?),
    };
    Ok((!rows.is_empty()).then_some(Pack { place, rows }))
}

const FILES: &str = "SELECT f.path, f.content, x.digest, f.language, f.size
    FROM files f JOIN facts x ON x.id = f.facts WHERE f.view = ?1 ORDER BY f.id LIMIT -1 OFFSET ?2";

fn file(row: &Row<'_>) -> rusqlite::Result<FileEntry> {
    Ok(FileEntry {
        path: text(row, 0)?,
        content: digest(row, 1)?,
        facts: digest(row, 2)?,
        language: text(row, 3)?,
        size: row.get(4)?,
    })
}

const GAPS: &str = "SELECT gap FROM view_gaps WHERE view = ?1 ORDER BY place LIMIT -1 OFFSET ?2";

/// Those bindings of a view that hold in it, in an order that is the same in every store.
const BINDINGS: &str = "SELECT r.file AS place, b.reference AS local, w.name AS witness,
            t.file AS target_place, b.target AS target, NULL AS outside,
            r.path, r.facts, t.path, t.facts, w.source, w.revision
        FROM bound_files r CROSS JOIN bindings b ON b.reference_file = r.id
            JOIN bound_files t ON t.id = b.target_file JOIN witnesses w ON w.id = b.witness
        WHERE r.view = ?1 AND r.file IS NOT NULL AND t.file IS NOT NULL
    UNION ALL SELECT r.file, b.reference, w.name, NULL, NULL, o.target, r.path, r.facts, NULL, NULL,
            w.source, w.revision
        FROM bound_files r CROSS JOIN bindings_outside b ON b.reference_file = r.id
            JOIN outsides o ON o.id = b.outside JOIN witnesses w ON w.id = b.witness
        WHERE r.view = ?1 AND r.file IS NOT NULL
    ORDER BY place, local, witness, target_place, target, outside LIMIT -1 OFFSET ?2";

fn binding(row: &Row<'_>) -> rusqlite::Result<BindingRow> {
    let is_outside = row.get_ref(5)?.data_type() != Type::Null;
    Ok(BindingRow {
        reference: end(row, 6, 1)?,
        target: if is_outside {
            BindingTarget::Outside(json(row, 5)?)
        } else {
            BindingTarget::Here(end(row, 8, 4)?)
        },
        source: json(row, 10)?,
        revision: text(row, 11)?,
    })
}

const OBSERVATIONS: &str =
    "SELECT o.target, o.test, o.result, t.path, t.facts, p.digest, p.revision
    FROM reports p JOIN observations o ON o.report = p.id JOIN bound_files t ON t.id = o.target_file
    WHERE p.view = ?1 AND t.file IS NOT NULL ORDER BY p.id, o.place LIMIT -1 OFFSET ?2";

fn observation(row: &Row<'_>) -> rusqlite::Result<ObservationRow> {
    Ok(ObservationRow {
        target: end(row, 3, 0)?,
        test: row.get(1)?,
        result: json(row, 2)?,
        report: digest(row, 5)?,
        revision: text(row, 6)?,
    })
}

/// The end of evidence whose path stands in the column `path`, with its facts in the one behind it.
fn end(row: &Row<'_>, path: usize, local: usize) -> rusqlite::Result<FactsEnd> {
    Ok(FactsEnd {
        path: text(row, path)?,
        facts: digest(row, path + 1)?,
        local: LocalId(row.get(local)?),
    })
}

/// Everybody who spoke of a view, with the files of it that they looked at.
fn witnesses(db: &Connection, view: i64) -> rusqlite::Result<Vec<WitnessRow>> {
    let mut covered = db.prepare_cached(
        "SELECT b.path, b.facts FROM covered c JOIN bound_files b ON b.id = c.file
            WHERE c.witness = ?1 AND b.file IS NOT NULL ORDER BY b.file",
    )?;
    let all = db
        .prepare_cached("SELECT id, source, revision FROM witnesses WHERE view = ?1 ORDER BY name")?
        .query_map([view], |row| {
            Ok((row.get(0)?, json(row, 1)?, text(row, 2)?))
        })?
        .collect::<rusqlite::Result<Vec<(i64, _, _)>>>()?;
    let mut rows = Vec::new();
    for (id, source, revision) in all {
        let files = covered
            .query_map([id], |row| {
                Ok(CoveredEntry {
                    path: text(row, 0)?,
                    facts: digest(row, 1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let row = |files: &[CoveredEntry]| WitnessRow {
            source: BindingSource::clone(&source),
            revision: Revision::clone(&revision),
            files: files.to_vec(),
        };
        if files.is_empty() {
            rows.push(row(&[]));
        }
        rows.extend(files.chunks(COVERED_IN_A_ROW).map(row));
    }
    Ok(rows)
}

const THE_FACTS: &str = "SELECT x.text FROM facts x WHERE x.shelf = ?2 AND x.digest = ?3
    AND EXISTS (SELECT 1 FROM files f WHERE f.facts = x.id AND f.view = ?1)";

const FACTS: &str = "SELECT x.digest, x.text FROM facts x WHERE x.shelf = ?2 AND x.digest >= ?3
    AND EXISTS (SELECT 1 FROM files f WHERE f.facts = x.id AND f.view = ?1) ORDER BY x.digest";

const TEXTS: &str = "SELECT x.digest, x.text
    FROM named n CROSS JOIN texts x ON x.shelf = ?2 AND x.digest = n.digest
    WHERE n.view = ?1 AND n.kind = 'texts' AND n.digest >= ?3 ORDER BY n.digest";

/// As many rows of a statement as a pack takes.
fn rows<T: Serialize>(
    db: &Connection,
    statement: &str,
    of: &[&dyn ToSql],
    read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, StoreError> {
    Filling::all(db.prepare_cached(statement)?.query_map(of, read)?)
}

/// As many parts as a pack takes of those behind a cursor, in the order of the digests.
fn parts<T: Serialize>(
    db: &Connection,
    view: &View,
    statement: &str,
    after: Option<PackCursor>,
    cut: impl Fn(&[u8]) -> Result<Vec<(u32, T)>, StoreError>,
) -> Result<Vec<T>, StoreError> {
    let last = match after {
        Some(PackCursor::Asked { digest, part }) => Some((digest, part)),
        Some(PackCursor::List { .. }) | None => None,
    };
    let from = last.map_or(Vec::new(), |(digest, _)| digest.as_bytes().to_vec());
    let mut statement = db.prepare_cached(statement)?;
    let mut rows = statement.query(params![view.id, view.shelf, from])?;
    let mut filling = Filling::default();
    while let Some(row) = rows.next()? {
        let digest = digest(row, 0)?;
        let deflated = row.get_ref(1)?.as_blob().map_err(rusqlite::Error::from)?;
        for (number, part) in cut(deflated)? {
            if last.is_some_and(|last| (digest, number) <= last) {
                continue;
            }
            if filling.add(part)?.is_some() {
                return Ok(filling.rows);
            }
        }
    }
    Ok(filling.rows)
}

fn numbered<T>(parts: Vec<T>, number: impl Fn(&T) -> u32) -> Vec<(u32, T)> {
    parts
        .into_iter()
        .map(|part| (number(&part), part))
        .collect()
}

fn canonical(deflated: &[u8]) -> Result<CanonicalFacts, StoreError> {
    Ok(CanonicalFacts::read(unpack(deflated, MOST_TEXT_BYTES)?))
}
