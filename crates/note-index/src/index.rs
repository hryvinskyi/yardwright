//! The shelves, and what stands on them.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::error::IndexError;
use crate::{file, numbers};

/// What a text is known by.
pub type Digest = [u8; 32];

/// What the index keeps of a document beside its sections.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    /// The document, as the caller numbers it.
    pub document: u64,
    pub path: String,
    /// Any word of the caller's by which a search may be narrowed.
    pub label: String,
    /// How much what is found in the document counts, where 1 is the usual.
    pub weight: f64,
    /// By which rules of the caller's the text was cut into sections.
    pub cut: u32,
    pub text: Digest,
}

/// A section of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// Where it stands in the text, in bytes.
    pub place: Range<usize>,
    /// All words by which it is found, those of the headings above it too.
    pub words: String,
    /// The beginning, of which its vector is made.
    pub opening: String,
}

/// What a vector is still to be made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opening {
    pub id: i64,
    pub words: String,
}

/// What a shelf holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    pub sections: u64,
    /// How many of them have no vector of the model.
    pub without_vector: u64,
}

/// An index in a file. Each call takes a connection of its own, and it can be used from several threads.
#[derive(Debug)]
pub struct Index {
    path: PathBuf,
    /// Open as long as the index: otherwise SQLite would write its log back at the end of each call.
    _anchor: Mutex<Connection>,
}

impl Index {
    /// Opens the index in a file, and makes it when there is none. Also says whether an index stood there that
    /// was thrown away, because it was damaged or of another layout. Nobody else may have the file open.
    ///
    /// # Errors
    /// [`IndexError::Foreign`] when something else than an index stands there; it stays as it is. Others when
    /// the file cannot be used.
    pub fn open(path: &Path) -> Result<(Self, bool), IndexError> {
        let was_thrown_away = file::prepare(path)?;
        let index = Self {
            path: path.to_owned(),
            _anchor: Mutex::new(file::connect(path)?),
        };
        Ok((index, was_thrown_away))
    }

    pub(crate) fn connect(&self) -> Result<Connection, IndexError> {
        file::connect(&self.path)
    }

    /// The names of the shelves.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be read.
    pub fn shelves(&self) -> Result<Vec<String>, IndexError> {
        let db = self.connect()?;
        let mut asked = db.prepare("SELECT name FROM shelves ORDER BY id")?;
        let names = asked.query_map([], |row| row.get(0))?;
        Ok(names.collect::<Result<_, _>>()?)
    }

    /// What is kept of the documents of a shelf, in the order of their numbers.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be read.
    pub fn documents(&self, shelf: &str) -> Result<Vec<Facts>, IndexError> {
        let db = self.connect()?;
        let mut asked = db.prepare(
            "SELECT d.document, d.path, d.label, d.weight, d.cut, d.text FROM documents d
                JOIN shelves s ON s.id = d.shelf WHERE s.name = ?1 ORDER BY d.document",
        )?;
        let documents = asked.query_map([shelf], |row| {
            Ok(Facts {
                document: row.get(0)?,
                path: row.get(1)?,
                label: row.get(2)?,
                weight: row.get(3)?,
                cut: row.get(4)?,
                text: row.get(5)?,
            })
        })?;
        Ok(documents.collect::<Result<_, _>>()?)
    }

    /// Puts a document on a shelf with its sections and the names it links to, in place of what was there of
    /// it.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be written.
    pub fn put(
        &self,
        shelf: &str,
        facts: &Facts,
        sections: &[Section],
        links: &BTreeSet<String>,
    ) -> Result<(), IndexError> {
        let mut db = self.connect()?;
        let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let shelf = made_shelf(&writing, shelf)?;
        let begun = take_away(&writing, shelf, facts.document)?;
        writing
            .prepare_cached(
                "INSERT INTO documents (shelf, document, path, label, weight, cut, text)
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?
            .execute(params![
                shelf,
                facts.document,
                facts.path,
                facts.label,
                facts.weight,
                facts.cut,
                facts.text
            ])?;
        let document = writing.last_insert_rowid();
        for section in sections {
            add_section(&writing, shelf, document, section)?;
        }
        for name in links {
            writing
                .prepare_cached("INSERT INTO links (document, name) VALUES (?1, ?2)")?
                .execute(params![document, name])?;
        }
        forget_openings(&writing, &begun)?;
        Ok(writing.commit()?)
    }

    /// Says where a document stands now, what it is and how much it counts. When its text is another
    /// one than is kept, or is to be cut in another way, nothing happens, and the answer is false.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be written.
    pub fn describe(&self, shelf: &str, facts: &Facts) -> Result<bool, IndexError> {
        let changed = self.connect()?.execute(
            "UPDATE documents SET path = ?3, label = ?4, weight = ?5
                WHERE document = ?2 AND text = ?6 AND cut = ?7 AND shelf = (SELECT id FROM shelves WHERE name = ?1)",
            params![
                shelf,
                facts.document,
                facts.path,
                facts.label,
                facts.weight,
                facts.text,
                facts.cut
            ],
        )?;
        Ok(changed > 0)
    }

    /// Takes documents from a shelf.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be written.
    pub fn remove(&self, shelf: &str, documents: &[u64]) -> Result<(), IndexError> {
        let mut db = self.connect()?;
        let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(shelf) = shelf_id(&writing, shelf)? {
            for document in documents {
                let begun = take_away(&writing, shelf, *document)?;
                forget_openings(&writing, &begun)?;
            }
        }
        Ok(writing.commit()?)
    }

    /// Takes a shelf away with all that stands on it.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be written.
    pub fn remove_shelf(&self, shelf: &str) -> Result<(), IndexError> {
        let mut db = self.connect()?;
        let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(shelf) = shelf_id(&writing, shelf)? {
            writing.execute("DELETE FROM documents WHERE shelf = ?1", [shelf])?;
            writing.execute_batch(&format!("DROP TABLE {}", words_of(shelf)))?;
            writing.execute("DELETE FROM openings WHERE shelf = ?1", [shelf])?;
            writing.execute("DELETE FROM shelves WHERE id = ?1", [shelf])?;
        }
        Ok(writing.commit()?)
    }

    /// At most `most` openings that no vector of `model` was made of yet, those that came first.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be read.
    pub fn without_vector(&self, model: &str, most: u32) -> Result<Vec<Opening>, IndexError> {
        let db = self.connect()?;
        let mut asked = db.prepare(
            "SELECT id, words FROM openings o
                WHERE NOT EXISTS (SELECT 1 FROM vectors WHERE opening = o.id AND model = ?1)
                ORDER BY id LIMIT ?2",
        )?;
        let openings = asked.query_map(params![model, most], |row| {
            Ok(Opening {
                id: row.get(0)?,
                words: row.get(1)?,
            })
        })?;
        Ok(openings.collect::<Result<_, _>>()?)
    }

    /// Keeps the vectors that `model` made of openings, and forgets those of other models. An opening that is
    /// gone meanwhile keeps none.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be written.
    pub fn put_vectors(&self, model: &str, made: &[(Opening, Vec<f32>)]) -> Result<(), IndexError> {
        let mut db = self.connect()?;
        let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (opening, vector) in made {
            // A number may be given again after its opening is gone; the words say whether it is the same one.
            writing
                .prepare_cached("DELETE FROM vectors WHERE opening = ?1")?
                .execute([opening.id])?;
            let numbers = numbers::kept(vector).unwrap_or_default();
            writing
                .prepare_cached(
                    "INSERT INTO vectors (opening, model, numbers)
                        SELECT id, ?2, ?3 FROM openings WHERE id = ?1 AND words = ?4",
                )?
                .execute(params![opening.id, model, numbers, opening.words])?;
        }
        Ok(writing.commit()?)
    }

    /// Takes the words of what was removed or replaced out of the file and out of the log beside it. Until then
    /// nothing finds them, but the bytes are there. It writes every full-text table anew, and while somebody
    /// reads, the log stays for the next time.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be written.
    pub fn purge(&self) -> Result<(), IndexError> {
        let db = self.connect()?;
        let shelves = db
            .prepare("SELECT id FROM shelves")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<i64>, _>>()?;
        for words in shelves.into_iter().map(words_of) {
            db.execute_batch(&format!(
                "INSERT INTO {words} ({words}) VALUES ('optimize')"
            ))?;
        }
        db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    /// How much of a shelf can be found by the vectors of `model`.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be read.
    pub fn standing(&self, shelf: &str, model: &str) -> Result<Standing, IndexError> {
        let standing = self.connect()?.query_row(
            "SELECT count(*), count(*) FILTER (WHERE v.opening IS NULL)
                FROM shelves h JOIN documents d ON d.shelf = h.id JOIN sections s ON s.document = d.id
                LEFT JOIN vectors v ON v.opening = s.opening AND v.model = ?2
                WHERE h.name = ?1",
            params![shelf, model],
            |row| {
                Ok(Standing {
                    sections: row.get(0)?,
                    without_vector: row.get(1)?,
                })
            },
        )?;
        Ok(standing)
    }

    /// The documents of a shelf that link to one of these names.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be read.
    pub fn linking_to(&self, shelf: &str, names: &[String]) -> Result<BTreeSet<u64>, IndexError> {
        let db = self.connect()?;
        let mut asked = db.prepare(
            "SELECT d.document FROM links l JOIN documents d ON d.id = l.document
                JOIN shelves s ON s.id = d.shelf WHERE l.name = ?2 AND s.name = ?1",
        )?;
        let mut found = BTreeSet::new();
        for name in names {
            for document in asked.query_map(params![shelf, name], |row| row.get(0))? {
                found.insert(document?);
            }
        }
        Ok(found)
    }
}

/// The table that holds the words of a shelf.
pub(crate) fn words_of(shelf: i64) -> String {
    format!("words_{shelf}")
}

pub(crate) fn shelf_id(db: &Connection, name: &str) -> rusqlite::Result<Option<i64>> {
    db.query_row("SELECT id FROM shelves WHERE name = ?1", [name], |row| {
        row.get(0)
    })
    .optional()
}

/// The shelf with this name, made when there is none.
fn made_shelf(writing: &Transaction<'_>, name: &str) -> rusqlite::Result<i64> {
    if let Some(shelf) = shelf_id(writing, name)? {
        return Ok(shelf);
    }
    writing.execute("INSERT INTO shelves (name) VALUES (?1)", [name])?;
    let shelf = writing.last_insert_rowid();
    // It keeps no text, only which words stand where.
    writing.execute_batch(&format!(
        "CREATE VIRTUAL TABLE {} USING fts5(words, content='', contentless_delete=1,
            tokenize='unicode61 remove_diacritics 2')",
        words_of(shelf)
    ))?;
    Ok(shelf)
}

/// Takes what is kept of a document from a shelf. Answers the openings its sections began with.
fn take_away(
    writing: &Transaction<'_>,
    shelf: i64,
    document: u64,
) -> rusqlite::Result<BTreeSet<i64>> {
    let begun = writing
        .prepare_cached(
            "SELECT s.opening FROM sections s JOIN documents d ON d.id = s.document
                WHERE d.shelf = ?1 AND d.document = ?2",
        )?
        .query_map(params![shelf, document], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    writing
        .prepare_cached(&format!(
            "DELETE FROM {} WHERE rowid IN (SELECT s.id FROM sections s JOIN documents d ON d.id = s.document
                WHERE d.shelf = ?1 AND d.document = ?2)",
            words_of(shelf)
        ))?
        .execute(params![shelf, document])?;
    writing
        .prepare_cached("DELETE FROM documents WHERE shelf = ?1 AND document = ?2")?
        .execute(params![shelf, document])?;
    Ok(begun)
}

fn add_section(
    writing: &Transaction<'_>,
    shelf: i64,
    document: i64,
    section: &Section,
) -> Result<(), IndexError> {
    let place = |at: usize| i64::try_from(at).map_err(|_| IndexError::TooLong);
    writing
        .prepare_cached("INSERT OR IGNORE INTO openings (shelf, words) VALUES (?1, ?2)")?
        .execute(params![shelf, section.opening])?;
    writing
        .prepare_cached(
            "INSERT INTO sections (document, start, until, opening)
                SELECT ?1, ?2, ?3, id FROM openings WHERE words = ?4 AND shelf = ?5",
        )?
        .execute(params![
            document,
            place(section.place.start)?,
            place(section.place.end)?,
            section.opening,
            shelf
        ])?;
    let id = writing.last_insert_rowid();
    writing
        .prepare_cached(&format!(
            "INSERT INTO {} (rowid, words) VALUES (?1, ?2)",
            words_of(shelf)
        ))?
        .execute(params![id, section.words])?;
    Ok(())
}

/// Forgets those of the openings that no section begins with any more, and their vectors.
fn forget_openings(writing: &Transaction<'_>, openings: &BTreeSet<i64>) -> rusqlite::Result<()> {
    let mut forget = writing.prepare_cached(
        "DELETE FROM openings WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM sections WHERE opening = ?1)",
    )?;
    for opening in openings {
        forget.execute([opening])?;
    }
    Ok(())
}
