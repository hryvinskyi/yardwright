//! The facts of files.

use rusqlite::{Connection, OptionalExtension, Row, params};
use yw_code_model::digest::Digest;
use yw_code_model::facts::{FactsVersion, FileFacts, GrammarVersion};
use yw_code_model::names::{Language, RelativePath};

use crate::codec::{Hash, digest, unreadable};
use crate::error::StoreError;
use crate::lean;
use crate::packed::{MOST_TEXT_BYTES, pack, unpack};
use crate::rows::{Lead, Rows};
use crate::source::ExtractError;

/// A file by everything but its content that decides which facts an extractor makes of it.
pub(crate) struct Recipe<'a> {
    pub(crate) shelf: i64,
    pub(crate) path: &'a RelativePath,
    pub(crate) language: &'a Language,
    pub(crate) version: FactsVersion,
    pub(crate) grammar: &'a GrammarVersion,
}

impl Recipe<'_> {
    /// The contents that this store saw parsed, each with its facts.
    pub(crate) fn parsed(&self, db: &Connection) -> rusqlite::Result<Vec<(Digest, i64)>> {
        db.prepare_cached(
            "SELECT content, facts FROM parsed WHERE shelf = ?1 AND path = ?2
                AND language = ?3 AND facts_version = ?4 AND grammar = ?5 ORDER BY content",
        )?
        .query_map(
            params![
                self.shelf,
                self.path.as_str(),
                self.language.as_str(),
                self.version.0,
                self.grammar.0
            ],
            |row| Ok((digest(row, 0)?, row.get(1)?)),
        )?
        .collect()
    }

    /// Remembers that these facts were made of a content here.
    pub(crate) fn is_parsed(
        &self,
        db: &Connection,
        content: Digest,
        facts: i64,
    ) -> rusqlite::Result<()> {
        db.prepare_cached("INSERT OR REPLACE INTO parsed VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?
            .execute(params![
                self.shelf,
                self.path.as_str(),
                Hash(content),
                self.language.as_str(),
                self.version.0,
                self.grammar.0,
                facts
            ])?;
        Ok(())
    }
}

/// Deletes everything that was made of the facts of an id. The words of a declaration go with it.
const DELETE_MADE: [&str; 9] = [
    "DELETE FROM outlines WHERE facts = ?1",
    "DELETE FROM declarations WHERE facts = ?1",
    "DELETE FROM refs WHERE facts = ?1",
    "DELETE FROM uses WHERE facts = ?1",
    "DELETE FROM runs WHERE facts = ?1",
    "DELETE FROM imports WHERE facts = ?1",
    "DELETE FROM leads WHERE facts = ?1",
    "DELETE FROM gaps WHERE facts = ?1",
    "DELETE FROM skeletons WHERE facts = ?1",
];

/// The facts of a file as they are written.
pub(crate) struct Encoded {
    digest: Digest,
    packed: Vec<u8>,
    rows: Rows,
    skeleton: Vec<u8>,
    /// The length of the text, by which the memory for all of it is reckoned.
    pub(crate) length: usize,
}

impl Encoded {
    /// Encodes facts that were checked.
    pub(crate) fn of(facts: &FileFacts) -> Result<Self, ExtractError> {
        let canonical = facts.canonical()?;
        let length = canonical.text().len();
        if length > MOST_TEXT_BYTES {
            return Err(format!("the facts are {length} bytes long, more than are kept").into());
        }
        Ok(Self {
            digest: canonical.digest(),
            packed: pack(canonical.text().as_bytes())?,
            rows: Rows::of(facts)?,
            skeleton: lean::squeezed_skeleton(facts)?,
            length,
        })
    }

    /// The id under which a shelf keeps these facts.
    fn kept(&self, db: &Connection, shelf: i64) -> rusqlite::Result<Option<i64>> {
        db.prepare_cached("SELECT id FROM facts WHERE shelf = ?1 AND digest = ?2")?
            .query_row(params![shelf, Hash(self.digest)], |row| row.get(0))
            .optional()
    }

    /// Keeps the facts as [`Encoded::put`] does. When they are kept, their text and all that was made of
    /// them is written once more under the same id, in whatever state it was.
    pub(crate) fn put_anew(&self, db: &Connection, shelf: i64) -> rusqlite::Result<i64> {
        let Some(id) = self.kept(db, shelf)? else {
            return self.put(db, shelf);
        };
        db.prepare_cached("UPDATE facts SET text = ?2 WHERE id = ?1")?
            .execute(params![id, self.packed])?;
        for delete in DELETE_MADE {
            db.prepare_cached(delete)?.execute([id])?;
        }
        self.write_made(db, id, shelf)?;
        Ok(id)
    }

    /// Keeps the facts, once on their shelf, and gives their id. Words that only these know are added to
    /// those that are kept.
    pub(crate) fn put(&self, db: &Connection, shelf: i64) -> rusqlite::Result<i64> {
        if let Some(id) = self.kept(db, shelf)? {
            self.rows.complete(db, id, shelf)?;
            return Ok(id);
        }
        db.prepare_cached("INSERT INTO facts (shelf, digest, text) VALUES (?1, ?2, ?3)")?
            .execute(params![shelf, Hash(self.digest), self.packed])?;
        let id = db.last_insert_rowid();
        self.write_made(db, id, shelf)?;
        Ok(id)
    }

    /// Writes what was made of the facts of an id.
    fn write_made(&self, db: &Connection, id: i64, shelf: i64) -> rusqlite::Result<()> {
        self.rows.write(db, id, shelf)?;
        put_skeleton(db, id, &self.skeleton)
    }
}

/// Whether the words of the text are not known here of which the facts of an id were made.
pub(crate) fn are_wordless(db: &Connection, shelf: i64, id: i64) -> rusqlite::Result<bool> {
    db.prepare_cached(
        "SELECT 1 FROM leads WHERE shelf = ?1 AND role = ?2 AND name = '' AND facts = ?3",
    )?
    .exists(params![shelf, Lead::Wordless.code(), id])
}

/// Deletes the facts that an older layout holds of texts of which nothing but the words was read, with
/// all that rests on them.
pub(crate) fn forget_plain_texts(db: &Connection) -> Result<(), StoreError> {
    Ok(db.execute_batch(include_str!("layout/5-texts.sql"))?)
}

/// The facts of an id. They were checked before they were kept.
pub(crate) fn get(db: &Connection, id: i64) -> rusqlite::Result<FileFacts> {
    db.prepare_cached("SELECT digest, text FROM facts WHERE id = ?1")?
        .query_row([id], |row| read(row, 0))
}

/// The facts whose digest stands in the column `first` and whose text in the one behind it. Another
/// text than that of the digest is as unreadable as none.
pub(crate) fn read(row: &Row<'_>, first: usize) -> rusqlite::Result<FileFacts> {
    let kept = digest(row, first)?;
    let packed = row.get_ref(first + 1)?.as_blob()?;
    let unpacked = unpack(packed, MOST_TEXT_BYTES).map_err(unreadable)?;
    if Digest::of(unpacked.as_bytes()) != kept {
        return Err(unreadable("the text has another digest"));
    }
    serde_json::from_str(&unpacked).map_err(unreadable)
}

/// Makes the rows of all facts that are kept.
pub(crate) fn make_all_rows(db: &Connection) -> Result<(), StoreError> {
    let mut all = db.prepare("SELECT id, shelf, digest, text FROM facts")?;
    let mut rows = all.query([])?;
    while let Some(row) = rows.next()? {
        let made = Rows::of(&read(row, 2)?).map_err(|error| StoreError::Damaged(error.into()))?;
        made.write(db, row.get(0)?, row.get(1)?)?;
    }
    Ok(())
}

fn put_skeleton(db: &Connection, id: i64, skeleton: &[u8]) -> rusqlite::Result<()> {
    db.prepare_cached("INSERT INTO skeletons VALUES (?1, ?2)")?
        .execute(params![id, skeleton])?;
    Ok(())
}

/// Makes the skeletons of all facts that are kept.
pub(crate) fn make_all_skeletons(db: &Connection) -> Result<(), StoreError> {
    let mut all = db.prepare("SELECT id, digest, text FROM facts")?;
    let mut rows = all.query([])?;
    while let Some(row) = rows.next()? {
        let made = lean::squeezed_skeleton(&read(row, 1)?);
        let made = made.map_err(|error| StoreError::Damaged(error.into()))?;
        put_skeleton(db, row.get(0)?, &made)?;
    }
    Ok(())
}

/// The condition that nothing needs the facts `x`: no view holds them, and no view that is on its way
/// names them.
macro_rules! nobody_needs_them {
    () => {
        "NOT EXISTS (SELECT 1 FROM files f WHERE f.facts = x.id)
            AND NOT EXISTS (SELECT 1 FROM named n JOIN views v ON v.id = n.view
                WHERE n.digest = x.digest AND n.kind = 'facts' AND v.shelf = x.shelf)"
    };
}

/// How many facts are left that no view holds, the last ones made. A branch that is gone back to is
/// then not parsed again, and a file that is saved all day does not fill the disk.
pub(crate) const MOST_UNUSED: u32 = 1000;

/// Deletes the facts that nothing needs but for the last `most` of them, and says how many went.
pub(crate) fn sweep(db: &Connection, most: u32) -> rusqlite::Result<u64> {
    delete_unused(db, &unused(db, most)?)
}

/// The facts that nothing needs, but for the last `most` of them.
pub(crate) fn unused(db: &Connection, most: u32) -> rusqlite::Result<Vec<i64>> {
    db.prepare_cached(concat!(
        "SELECT x.id FROM facts x WHERE ",
        nobody_needs_them!(),
        " ORDER BY x.id DESC LIMIT -1 OFFSET ?1"
    ))?
    .query_map([most], |row| row.get(0))?
    .collect()
}

/// Deletes those of these facts that nothing needs by now, and says how many went.
pub(crate) fn delete_unused(db: &Connection, unused: &[i64]) -> rusqlite::Result<u64> {
    let mut delete = db.prepare_cached(concat!(
        "DELETE FROM facts AS x WHERE x.id = ?1 AND ",
        nobody_needs_them!()
    ))?;
    let mut deleted = 0;
    for id in unused {
        deleted += u64::from(delete.execute([id])? > 0);
    }
    Ok(deleted)
}
