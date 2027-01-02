//! What a caller found when it looked at documents, and which ones it still has to look at.

use rusqlite::{TransactionBehavior, named_params, params};

use crate::error::IndexError;
use crate::index::{Digest, Index, shelf_id};
use crate::search::LOOKED_IN;

/// Something that was found in a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Of two findings the one with the lower rank comes first.
    pub rank: u8,
    /// Of two with one rank the one with the higher number comes first.
    pub since: i64,
    /// What the caller says of it.
    pub said: String,
}

/// Where a finding stands among all of a shelf: by rank, by number, by the path of its document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub rank: u8,
    pub since: i64,
    pub path: String,
    pub document: u64,
    pub kind: String,
    pub nth: u32,
}

/// A finding of a shelf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedFinding {
    pub turn: Turn,
    /// The text in which it was found.
    pub text: Digest,
    pub said: String,
}

/// Which findings are asked for.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sought<'a> {
    pub rank: Option<u8>,
    /// Only in documents with this label.
    pub label: Option<&'a str>,
    /// Only in documents whose path begins so.
    pub within: Option<&'a str>,
    /// Only those that come after this one.
    pub after: Option<&'a Turn>,
}

impl Index {
    /// At most `most` documents of a shelf that are to be looked at in this way, and how many there are.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be read.
    pub fn to_look_at(
        &self,
        shelf: &str,
        kind: &str,
        most: u32,
    ) -> Result<(Vec<u64>, u64), IndexError> {
        const OPEN: &str = "FROM documents d JOIN shelves s ON s.id = d.shelf WHERE s.name = ?1
            AND NOT EXISTS (SELECT 1 FROM looked WHERE document = d.id AND kind = ?2)";
        let mut db = self.connect()?;
        let reading = db.transaction()?;
        let count = reading.query_row(
            &format!("SELECT count(*) {OPEN}"),
            params![shelf, kind],
            |row| row.get(0),
        )?;
        let mut asked = reading.prepare(&format!(
            "SELECT d.document {OPEN} ORDER BY d.document LIMIT ?3"
        ))?;
        let found = asked.query_map(params![shelf, kind, most], |row| row.get(0))?;
        Ok((found.collect::<Result<_, _>>()?, count))
    }

    /// Keeps what was found in a document that says `text`, in place of what was found in this way before. A
    /// document that is not on the shelf any more keeps nothing.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be written.
    pub fn put_findings(
        &self,
        shelf: &str,
        document: u64,
        kind: &str,
        text: &Digest,
        found: &[Finding],
    ) -> Result<(), IndexError> {
        let mut db = self.connect()?;
        let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        writing.execute(
            "DELETE FROM findings WHERE kind = ?3 AND document IN (SELECT d.id FROM documents d
                JOIN shelves s ON s.id = d.shelf WHERE s.name = ?1 AND d.document = ?2)",
            params![shelf, document, kind],
        )?;
        writing.execute(
            "INSERT OR IGNORE INTO looked (document, kind) SELECT d.id, ?3 FROM documents d
                JOIN shelves s ON s.id = d.shelf WHERE s.name = ?1 AND d.document = ?2",
            params![shelf, document, kind],
        )?;
        let mut keep = writing.prepare(
            "INSERT INTO findings (document, kind, nth, text, rank, since, said)
                SELECT d.id, ?3, ?4, ?5, ?6, ?7, ?8 FROM documents d
                JOIN shelves s ON s.id = d.shelf WHERE s.name = ?1 AND d.document = ?2",
        )?;
        for (one, nth) in found.iter().zip(0_u32..) {
            keep.execute(params![
                shelf, document, kind, nth, text, one.rank, one.since, one.said
            ])?;
        }
        drop(keep);
        Ok(writing.commit()?)
    }

    /// Has the documents that link to one of these names looked at in this way again. What was found in them
    /// stays until then.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be written.
    pub fn look_again_at_linking(
        &self,
        shelf: &str,
        kind: &str,
        names: &[String],
    ) -> Result<(), IndexError> {
        let mut db = self.connect()?;
        let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut forget = writing.prepare(
            "DELETE FROM looked WHERE kind = ?2 AND document IN (SELECT d.id FROM links l
                JOIN documents d ON d.id = l.document JOIN shelves s ON s.id = d.shelf
                WHERE l.name = ?3 AND s.name = ?1)",
        )?;
        for name in names {
            forget.execute(params![shelf, kind, name])?;
        }
        drop(forget);
        Ok(writing.commit()?)
    }

    /// The same for every document of a shelf.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be written.
    pub fn look_again_at_all(&self, shelf: &str, kind: &str) -> Result<(), IndexError> {
        self.connect()?.execute(
            "DELETE FROM looked WHERE kind = ?2 AND document IN (SELECT d.id FROM documents d
                JOIN shelves s ON s.id = d.shelf WHERE s.name = ?1)",
            params![shelf, kind],
        )?;
        Ok(())
    }

    /// At most `most` findings of a shelf, in their turn.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be read.
    pub fn findings(
        &self,
        shelf: &str,
        sought: &Sought<'_>,
        most: u32,
    ) -> Result<Vec<ListedFinding>, IndexError> {
        let db = self.connect()?;
        let Some(shelf) = shelf_id(&db, shelf)? else {
            return Ok(Vec::new());
        };
        let mut asked = db.prepare(&format!(
            "SELECT f.rank, f.since, d.path, d.document, f.kind, f.nth, f.text, f.said
                FROM findings f JOIN documents d ON d.id = f.document
                WHERE {LOOKED_IN} AND (:rank IS NULL OR f.rank = :rank)
                AND (:after_rank IS NULL OR (f.rank, -f.since, d.path, d.document, f.kind, f.nth)
                    > (:after_rank, -:after_since, :after_path, :after_document, :after_kind, :after_nth))
                ORDER BY f.rank, -f.since, d.path, d.document, f.kind, f.nth LIMIT :most"
        ))?;
        let after = sought.after;
        let found = asked.query_map(
            named_params! {
                ":shelf": shelf,
                ":label": sought.label,
                ":within": sought.within,
                ":rank": sought.rank,
                ":after_rank": after.map(|turn| turn.rank),
                ":after_since": after.map(|turn| turn.since),
                ":after_path": after.map(|turn| &turn.path),
                ":after_document": after.map(|turn| turn.document),
                ":after_kind": after.map(|turn| &turn.kind),
                ":after_nth": after.map(|turn| turn.nth),
                ":most": most,
            },
            |row| {
                Ok(ListedFinding {
                    turn: Turn {
                        rank: row.get(0)?,
                        since: row.get(1)?,
                        path: row.get(2)?,
                        document: row.get(3)?,
                        kind: row.get(4)?,
                        nth: row.get(5)?,
                    },
                    text: row.get(6)?,
                    said: row.get(7)?,
                })
            },
        )?;
        Ok(found.collect::<Result<_, _>>()?)
    }
}
