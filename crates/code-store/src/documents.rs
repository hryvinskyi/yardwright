//! What readers of documents made of their texts.

use rusqlite::{Connection, OptionalExtension, params};
use yw_code_model::digest::Digest;
use yw_code_model::names::RelativePath;
use yw_code_model::snapshot::Shelf;

use crate::codec::{Hash, unreadable};
use crate::error::StoreError;
use crate::packed::{MOST_TEXT_BYTES, pack, unpack};
use crate::view::{make_shelf, shelf};

/// How many texts of one document are known: those of the views that are asked about by turns.
const MOST_TEXTS: u32 = 4;

/// A text of a document, and who reads it.
#[derive(Debug, Clone, Copy)]
pub struct DocumentKey<'a> {
    /// Where the document is.
    pub path: &'a RelativePath,
    /// The digest of its text.
    pub content: Digest,
    /// What reads it, with the version of its rules.
    pub reader: &'a str,
}

/// What was made of a text; none when it is not known.
pub(crate) fn get(
    db: &Connection,
    of: &Shelf,
    key: &DocumentKey<'_>,
) -> Result<Option<String>, StoreError> {
    let Some(shelf) = shelf(db, of)? else {
        return Ok(None);
    };
    let said = db
        .prepare_cached(
            "SELECT said FROM documents
                WHERE shelf = ?1 AND path = ?2 AND content = ?3 AND reader = ?4",
        )?
        .query_row(
            params![shelf, key.path.as_str(), Hash(key.content), key.reader],
            |row| unpack(row.get_ref(0)?.as_blob()?, MOST_TEXT_BYTES).map_err(unreadable),
        )
        .optional()?;
    Ok(said)
}

/// Keeps what was made of a text, and forgets the oldest ones of the same document.
pub(crate) fn put(
    db: &Connection,
    of: &Shelf,
    key: &DocumentKey<'_>,
    said: &str,
) -> Result<(), StoreError> {
    let shelf = make_shelf(db, of)?;
    let path = key.path.as_str();
    db.prepare_cached(
        "INSERT OR REPLACE INTO documents (shelf, path, content, reader, said)
            VALUES (?1, ?2, ?3, ?4, ?5)",
    )?
    .execute(params![
        shelf,
        path,
        Hash(key.content),
        key.reader,
        pack(said.as_bytes())?
    ])?;
    db.prepare_cached(
        "DELETE FROM documents WHERE id IN (SELECT id FROM documents
            WHERE shelf = ?1 AND path = ?2 ORDER BY id DESC LIMIT -1 OFFSET ?3)",
    )?
    .execute(params![shelf, path, MOST_TEXTS])?;
    Ok(())
}

/// Forgets all of them. Each is made again of its text.
pub(crate) fn forget(db: &Connection) -> rusqlite::Result<()> {
    db.execute("DELETE FROM documents", []).map(|_| ())
}
