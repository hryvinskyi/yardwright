//! A view that is being made of packs.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use yw_code_model::digest::Digest;
use yw_code_model::names::Language;
use yw_code_model::publication::{
    ArchiveError, AskedKind, MOST_PUBLICATION_BYTES, Manifest, Pack, PackKind, PackRows, Receipt,
    Requirements,
};
use yw_code_model::reader::Page;

use super::asked::{self, Sent};
use super::checking::Progress;
use super::failure::Outcome;
use crate::codec::{Hash, Json, digest, json};
use crate::packed::pack as deflate;
use crate::view;

/// What the files of a view name and a table does not have.
macro_rules! missing_from {
    ($table:literal) => {
        concat!(
            "SELECT n.digest FROM named n WHERE n.view = ?1 AND n.kind = ?2 AND n.digest > ?3
                AND NOT EXISTS (SELECT 1 FROM ",
            $table,
            " x WHERE x.shelf = ?4 AND x.digest = n.digest) ORDER BY n.digest LIMIT ?5"
        )
    };
}

/// What is known of an arrival.
pub(crate) struct Arrival {
    pub(crate) view: i64,
    pub(crate) shelf: i64,
    pub(crate) manifest: Manifest,
    pub(crate) requirements: Requirements,
    pub(crate) progress: Progress,
}

/// What has to hold in the transaction that keeps something of an arrival.
pub(crate) type Guard<'a> = &'a dyn Fn(&Transaction<'_>) -> Outcome<()>;

impl Arrival {
    /// Makes a view for a snapshot of which nothing arrived yet, and gives its id.
    pub(crate) fn begin(
        db: &Connection,
        shelf: i64,
        manifest: &Manifest,
        requirements: &Requirements,
    ) -> rusqlite::Result<i64> {
        let view = view::make_arriving(db, shelf, manifest)?;
        db.execute(
            "INSERT INTO arrivals VALUES (?1, ?2, ?3, 0, ?4)",
            params![
                view,
                Json(manifest),
                Json(requirements),
                Json(Progress::default())
            ],
        )?;
        Ok(view)
    }

    /// The arrival of a view; none when it was given up, or has arrived.
    pub(crate) fn find(db: &Connection, view: i64) -> rusqlite::Result<Option<Self>> {
        db.prepare_cached(
            "SELECT v.shelf, a.manifest, a.requirements, a.progress
                FROM arrivals a JOIN views v ON v.id = a.view WHERE a.view = ?1",
        )?
        .query_row([view], |row| {
            Ok(Self {
                view,
                shelf: row.get(0)?,
                manifest: json(row, 1)?,
                requirements: json(row, 2)?,
                progress: json(row, 3)?,
            })
        })
        .optional()
    }

    /// Takes a pack. Everything that can be found out about it alone is found out before others are
    /// kept from writing.
    pub(crate) fn receive(
        &self,
        db: &mut Connection,
        pack: &Pack,
        guard: Guard<'_>,
    ) -> Outcome<Receipt> {
        pack.check()?;
        match &pack.rows {
            PackRows::Facts(parts) => asked::receive(db, self, Sent::facts(parts), guard),
            PackRows::Texts(parts) => asked::receive(db, self, Sent::texts(parts), guard),
            PackRows::Files(_)
            | PackRows::Packages(_)
            | PackRows::Interfaces(_)
            | PackRows::Witnesses(_)
            | PackRows::Bindings(_)
            | PackRows::Observations(_)
            | PackRows::Gaps(_) => self.receive_promised(db, pack, guard),
        }
    }

    fn receive_promised(
        &self,
        db: &mut Connection,
        pack: &Pack,
        guard: Guard<'_>,
    ) -> Outcome<Receipt> {
        let (kind, place) = (pack.kind(), pack.place);
        let text = pack.encode()?;
        let digest = Digest::of(text.as_bytes());
        let deflated = deflate(text.as_bytes())?;
        let rows = u64::try_from(pack.rows.len()).unwrap_or(u64::MAX);

        let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        guard(&writing)?;
        let before = arrived(&writing, self.view, kind)?;
        if let Some((there, _)) = before.get(&place) {
            if *there != digest {
                return Err(ArchiveError::PlaceTaken { kind, place }.into());
            }
            writing.commit()?;
            return Ok(Receipt { was_there: true });
        }
        let all = before
            .values()
            .fold(rows, |sum, (_, rows)| sum.saturating_add(*rows));
        if !self.manifest.announces(kind, place, all) {
            return Err(ArchiveError::NotAnnounced { kind, place }.into());
        }
        self.count_bytes(&writing, text.len())?;
        writing.execute(
            "INSERT INTO arrived VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![self.view, kind.name(), place, Hash(digest), rows, deflated],
        )?;
        if let PackRows::Files(files) = &pack.rows {
            let mut name =
                writing.prepare_cached("INSERT OR IGNORE INTO named VALUES (?1, ?2, ?3)")?;
            for file in files {
                name.execute(params![
                    self.view,
                    name_of(AskedKind::Facts),
                    Hash(file.facts)
                ])?;
                // A file that nothing reads may hold any secret, so its text stays where it is.
                if self.manifest.texts && file.language != Language::text() {
                    name.execute(params![
                        self.view,
                        name_of(AskedKind::Texts),
                        Hash(file.content)
                    ])?;
                }
            }
        }
        writing.commit()?;
        Ok(Receipt { was_there: false })
    }

    /// Adds to what this arrival has taken so far, which ends at a limit.
    pub(super) fn count_bytes(&self, db: &Connection, bytes: usize) -> Outcome<()> {
        let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
        let all: u64 = db
            .prepare_cached("SELECT bytes FROM arrivals WHERE view = ?1")?
            .query_row([self.view], |row| row.get(0))?;
        let all = all.saturating_add(bytes);
        if all > MOST_PUBLICATION_BYTES {
            return Err(ArchiveError::TooLarge.into());
        }
        db.prepare_cached("UPDATE arrivals SET bytes = ?2 WHERE view = ?1")?
            .execute(params![self.view, all])?;
        Ok(())
    }

    /// What its files name and its shelf does not hold.
    pub(crate) fn missing(
        &self,
        db: &Connection,
        kind: AskedKind,
        after: Option<&Digest>,
        most: usize,
    ) -> rusqlite::Result<Page<Digest>> {
        let statement = match kind {
            AskedKind::Facts => missing_from!("facts"),
            AskedKind::Texts => missing_from!("texts"),
        };
        let after = after.map_or(Vec::new(), |after| after.as_bytes().to_vec());
        let limit = i64::try_from(most).unwrap_or(i64::MAX).saturating_add(1);
        let mut rows = db
            .prepare_cached(statement)?
            .query_map(
                params![self.view, name_of(kind), after, self.shelf, limit],
                |row| digest(row, 0),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let more = rows.len() > most;
        rows.truncate(most);
        Ok(Page { rows, more })
    }
}

/// How a kind is called in the tables.
pub(super) const fn name_of(kind: AskedKind) -> &'static str {
    kind.packs().name()
}

/// The packs of one kind that arrived, by their places, each with its digest and the number of its rows.
pub(super) fn arrived(
    db: &Connection,
    view: i64,
    kind: PackKind,
) -> rusqlite::Result<BTreeMap<u32, (Digest, u64)>> {
    db.prepare_cached("SELECT place, digest, rows FROM arrived WHERE view = ?1 AND kind = ?2")?
        .query_map(params![view, kind.name()], |row| {
            Ok((row.get(0)?, (digest(row, 1)?, row.get(2)?)))
        })?
        .collect()
}
