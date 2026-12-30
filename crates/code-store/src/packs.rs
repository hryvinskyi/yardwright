//! The packs of a view, by which it is published, exported and taken into another store.

mod evidence;

use std::collections::BTreeMap;
use std::mem;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use yw_code_model::digest::Digest;
use yw_code_model::facts::CanonicalFacts;
use yw_code_model::names::RelativePath;
use yw_code_model::publication::{
    FileEntry, Fill, MOST_PACKS, Manifest, Pack, PackCursor, PackKind, PackRows, PackSummary,
    PartMark, Passed, TextPart,
};

use crate::codec::{Hash, digest, json, text};
use crate::error::StoreError;
use crate::key::ViewKey;
use crate::packed::{MOST_TEXT_BYTES, unpack};
use crate::store::Store;
use crate::texts;
use crate::view::{self, View};

impl Store {
    /// What a view consists of, with a summary of the packs that [`Store::packs_of`] gives of it.
    ///
    /// # Errors
    /// [`StoreError::NoView`] when there is no such view, [`StoreError::Packs`] when it has more packs
    /// than can be published, and others when it cannot be read or sent.
    pub fn manifest(&self, key: &ViewKey) -> Result<Manifest, StoreError> {
        let mut db = self.connect()?;
        let reading = db.transaction()?;
        let view = View::get(&reading, key)?;
        let most = usize::try_from(MOST_PACKS).unwrap_or(usize::MAX);
        let mut packs = BTreeMap::new();
        for kind in PackKind::PROMISED {
            let mut sent = Vec::new();
            let mut from = Some(PackCursor::first(kind));
            while let Some(cursor) = from
                && let Some(pack) = next(&reading, &view, &cursor)?
            {
                from = PackCursor::behind(Some(&cursor), &pack);
                let rows = u64::try_from(pack.rows.len()).unwrap_or(u64::MAX);
                sent.push((Digest::of(pack.encode()?.as_bytes()), rows));
                // Packs that did not go on would be read for ever.
                if sent.len() > most {
                    return Err(StoreError::Packs);
                }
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
        let from = match after {
            Some(text) => PackCursor::read(kind, text).ok_or(StoreError::Cursor)?,
            None => PackCursor::first(kind),
        };
        let mut db = self.connect()?;
        let reading = db.transaction()?;
        let view = View::get(&reading, key)?;
        next(&reading, &view, &from)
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

/// The pack that begins at a cursor. Each statement begins at the row behind it, so that the last pack of
/// a list is found as fast as the first.
fn next(db: &Connection, view: &View, from: &PackCursor) -> Result<Option<Pack>, StoreError> {
    let rows = match &from.passed {
        Passed::Files(last) => {
            let last = last.as_ref().map_or("", RelativePath::as_str);
            let mut files = db.prepare_cached(FILES)?;
            PackRows::Files(Filling::all(
                files.query_map(params![view.id, last], file)?,
            )?)
        }
        Passed::Packages(sent) => PackRows::Packages(listed(db, view, from.kind(), *sent)?),
        Passed::Interfaces(sent) => PackRows::Interfaces(listed(db, view, from.kind(), *sent)?),
        Passed::Gaps(sent) => {
            let mut gaps = db.prepare_cached(GAPS)?;
            let gaps = gaps.query_map(params![view.id, sent], |row| json(row, 0))?;
            PackRows::Gaps(Filling::all(gaps)?)
        }
        Passed::Witnesses(last) => {
            PackRows::Witnesses(evidence::witnesses(db, view.id, last.as_ref())?)
        }
        Passed::Bindings(last) => {
            PackRows::Bindings(evidence::bindings(db, view.id, last.as_ref())?)
        }
        Passed::Observations(last) => {
            PackRows::Observations(evidence::observations(db, view.id, last.as_ref())?)
        }
        Passed::Facts(last) => PackRows::Facts(parts(db, view, FACTS, *last, |deflated| {
            Ok(numbered(canonical(deflated)?.parts(), |part| part.part))
        })?),
        Passed::Texts(last) => PackRows::Texts(parts(db, view, TEXTS, *last, |deflated| {
            let text = texts::read(deflated)?;
            Ok(numbered(TextPart::cut(&text), |part| part.part))
        })?),
    };
    let place = from.place;
    Ok((!rows.is_empty()).then_some(Pack { place, rows }))
}

const FILES: &str = "SELECT f.path, f.content, x.digest, f.language, f.size
    FROM files f CROSS JOIN facts x ON x.id = f.facts WHERE f.view = ?1 AND f.path > ?2
    ORDER BY f.path";

fn file(row: &Row<'_>) -> rusqlite::Result<FileEntry> {
    Ok(FileEntry {
        path: text(row, 0)?,
        content: digest(row, 1)?,
        facts: digest(row, 2)?,
        language: text(row, 3)?,
        size: row.get(4)?,
    })
}

/// The places of these have no hole, so that the number of rows that were sent is the next place.
const GAPS: &str = "SELECT gap FROM view_gaps WHERE view = ?1 AND place >= ?2 ORDER BY place";

/// Packages or statements of interfaces. Their places have no hole either.
fn listed<T: Serialize + DeserializeOwned>(
    db: &Connection,
    view: &View,
    kind: PackKind,
    sent: u32,
) -> Result<Vec<T>, StoreError> {
    let mut rows = db.prepare_cached(view::LISTED)?;
    Filling::all(rows.query_map(params![view.id, kind.name(), sent], |row| json(row, 0))?)
}

const THE_FACTS: &str = "SELECT x.text FROM facts x WHERE x.shelf = ?2 AND x.digest = ?3
    AND EXISTS (SELECT 1 FROM files f WHERE f.facts = x.id AND f.view = ?1)";

const FACTS: &str = "SELECT x.digest, x.text FROM facts x WHERE x.shelf = ?2 AND x.digest >= ?3
    AND EXISTS (SELECT 1 FROM files f WHERE f.facts = x.id AND f.view = ?1) ORDER BY x.digest";

const TEXTS: &str = "SELECT x.digest, x.text
    FROM named n CROSS JOIN texts x ON x.shelf = ?2 AND x.digest = n.digest
    WHERE n.view = ?1 AND n.kind = 'texts' AND n.digest >= ?3 ORDER BY n.digest";

/// As many parts as a pack takes of those behind a cursor, in the order of the digests.
fn parts<T: Serialize>(
    db: &Connection,
    view: &View,
    statement: &str,
    last: Option<PartMark>,
    cut: impl Fn(&[u8]) -> Result<Vec<(u32, T)>, StoreError>,
) -> Result<Vec<T>, StoreError> {
    let from = last.map_or(Vec::new(), |last| last.digest.as_bytes().to_vec());
    let mut statement = db.prepare_cached(statement)?;
    let mut rows = statement.query(params![view.id, view.shelf, from])?;
    let mut filling = Filling::default();
    while let Some(row) = rows.next()? {
        let digest = digest(row, 0)?;
        let deflated = row.get_ref(1)?.as_blob().map_err(rusqlite::Error::from)?;
        for (number, part) in cut(deflated)? {
            if last.is_some_and(|last| (digest, number) <= (last.digest, last.part)) {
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
