//! The texts of the versions, which take less room once another one has followed them.

use std::collections::BTreeSet;

use async_trait::async_trait;
use sha2::{Digest, Sha256};
use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{HistoryPacking, StoreError, StoreResult, Tx};
use yw_domain::document::ContentDigest;
use yw_domain::ids::{DocumentId, ProjectId};
use yw_text_history::Packed;

use crate::codec::{Fields, int, json};
use crate::error::{corrupt, unstorable};
use crate::{SqliteStore, SqliteTx};

/// Of how many places in the history one has a whole text at least: what a text is read through grows with it.
const WHOLE_EVERY: i64 = 50;

pub(super) fn digest_of(text: &str) -> ContentDigest {
    ContentDigest::from_bytes(Sha256::digest(text.as_bytes()).into())
}

/// A text as it is stored.
enum Stored {
    Plain(String),
    Packed { packed: Packed, size: usize },
}

fn stored(row: &SqliteRow) -> StoreResult<Stored> {
    let f = Fields::of(row, "document_texts");
    if let Some(plain) = f.opt_text("plain")? {
        return Ok(Stored::Plain(plain));
    }
    let packed: Vec<u8> = row
        .try_get("packed")
        .map_err(|error| f.bad("packed", error))?;
    let size = usize::try_from(f.number("size")?).map_err(|error| f.bad("size", error))?;
    Ok(Stored::Packed {
        packed: Packed::from_bytes(packed),
        size,
    })
}

impl Stored {
    /// The text; `later` is the one after it, which a difference needs.
    fn unpacked(self, later: Option<&str>) -> StoreResult<String> {
        match self {
            Self::Plain(text) => Ok(text),
            Self::Packed { packed, size } => packed
                .unpacked(later, size)
                .map_err(|error| corrupt(format!("document_texts.packed: {error}"))),
        }
    }
}

/// The text of the last of these, each of which is read through the one before it.
fn unpacked(chain: Vec<Stored>) -> StoreResult<Option<String>> {
    let mut later: Option<String> = None;
    for one in chain {
        later = Some(one.unpacked(later.as_deref())?);
    }
    Ok(later)
}

/// What the texts of a stretch that stay are to be kept in once those at `gone` are deleted; only those that
/// were kept as their difference from one that goes.
fn repacked(stretch: Vec<(i64, Stored)>, gone: &BTreeSet<i64>) -> StoreResult<Vec<(i64, Packed)>> {
    let mut anew = Vec::new();
    let mut later: Option<String> = None;
    let mut later_goes = false;
    let mut staying: Option<String> = None;
    for (ordinal, one) in stretch {
        let text = one.unpacked(later.as_deref())?;
        let goes = gone.contains(&ordinal);
        if !goes {
            if later_goes {
                let packed = staying.as_deref().map_or_else(
                    || Packed::whole(&text),
                    |staying| Packed::earlier(&text, staying),
                );
                anew.push((ordinal, packed));
            }
            staying = Some(text.clone());
        }
        later_goes = goes;
        later = Some(text);
    }
    Ok(anew)
}

/// Runs what takes the processor for long away from the threads that answer requests.
async fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> StoreResult<T> {
    let done = tokio::task::spawn_blocking(work).await;
    done.map_err(|error| StoreError::Backend(Box::new(error)))
}

/// A text that waits to be packed, and the one after it.
struct Waiting {
    ordinal: i64,
    text: String,
    next: i64,
    later: String,
}

impl SqliteTx {
    /// Stores the text of the version at `ordinal`, which is the latest.
    pub(super) async fn insert_text(
        &mut self,
        project: i64,
        document: i64,
        ordinal: i64,
        text: String,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO document_texts (project_id, document_id, ordinal, is_whole, plain) \
             VALUES (?1, ?2, ?3, 1, ?4)",
        );
        let statement = statement.bind(project).bind(document).bind(ordinal);
        self.run(statement.bind(text)).await?;
        Ok(())
    }

    /// Stores for the version at `ordinal` the text of the one before it, if that has one.
    pub(super) async fn copy_text(
        &mut self,
        project: i64,
        document: i64,
        ordinal: i64,
    ) -> StoreResult<()> {
        if ordinal == 1 {
            return Err(unstorable(
                "a first version that says to hold what the one before it holds",
            ));
        }
        let statement = sqlx::query(
            "INSERT INTO document_texts (project_id, document_id, ordinal, is_whole, plain) \
             SELECT project_id, document_id, ?3, 1, plain FROM document_texts \
             WHERE project_id = ?1 AND document_id = ?2 AND ordinal = ?3 - 1",
        );
        self.run(statement.bind(project).bind(document).bind(ordinal))
            .await?;
        Ok(())
    }

    /// The text at `ordinal`, if there is one.
    pub(super) async fn text_at(
        &mut self,
        project: i64,
        document: i64,
        ordinal: i64,
    ) -> StoreResult<Option<String>> {
        let statement = sqlx::query(
            "SELECT t.ordinal, t.plain, t.packed, v.size FROM document_texts t \
             JOIN document_versions v ON v.project_id = t.project_id \
                 AND v.document_id = t.document_id AND v.ordinal = t.ordinal \
             WHERE t.project_id = ?1 AND t.document_id = ?2 AND t.ordinal >= ?3 \
             AND t.ordinal <= (SELECT MIN(w.ordinal) FROM document_texts w \
                 WHERE w.project_id = ?1 AND w.document_id = ?2 AND w.ordinal >= ?3 \
                 AND w.is_whole = 1) \
             ORDER BY t.ordinal DESC",
        );
        let statement = statement.bind(project).bind(document).bind(ordinal);
        let rows = self.all(statement).await?;
        let is_there = match rows.last() {
            Some(row) => Fields::of(row, "document_texts").int("ordinal")? == ordinal,
            None => false,
        };
        if !is_there {
            return Ok(None);
        }
        let chain: Vec<Stored> = rows.iter().map(stored).collect::<StoreResult<_>>()?;
        aside(move || unpacked(chain)).await?
    }

    /// Deletes the texts at these places. One that is kept as its difference from a text that goes is made anew
    /// of the next one that stays.
    pub(super) async fn erase_texts(
        &mut self,
        project: i64,
        document: i64,
        ordinals: &BTreeSet<i64>,
    ) -> StoreResult<()> {
        for stretch in self.stretches(project, document).await? {
            let mut ahead = stretch.iter().zip(stretch.iter().skip(1));
            if !ahead.any(|(later, one)| ordinals.contains(later) && !ordinals.contains(one)) {
                continue;
            }
            let chain = self.stretch(project, document, &stretch).await?;
            let gone = ordinals.clone();
            let anew = aside(move || repacked(chain, &gone)).await??;
            for (ordinal, packed) in anew {
                let statement = sqlx::query(
                    "UPDATE document_texts SET packed = ?4, is_whole = ?5 \
                     WHERE project_id = ?1 AND document_id = ?2 AND ordinal = ?3",
                );
                let statement = statement.bind(project).bind(document).bind(ordinal);
                let is_whole = packed.is_whole();
                self.run(statement.bind(packed.into_bytes()).bind(is_whole))
                    .await?;
            }
        }
        let gone = json(ordinals)?;
        let statement = sqlx::query(
            "DELETE FROM document_texts WHERE project_id = ?1 AND document_id = ?2 \
             AND ordinal IN (SELECT value FROM json_each(?3))",
        );
        self.run(statement.bind(project).bind(document).bind(gone))
            .await?;
        Ok(())
    }

    /// The places of a document's texts, the latest first, in the stretches that are read through one whole text:
    /// each begins with it.
    async fn stretches(&mut self, project: i64, document: i64) -> StoreResult<Vec<Vec<i64>>> {
        let statement = sqlx::query(
            "SELECT ordinal, is_whole FROM document_texts \
             WHERE project_id = ?1 AND document_id = ?2 ORDER BY ordinal DESC",
        );
        let rows = self.all(statement.bind(project).bind(document)).await?;
        let mut stretches: Vec<Vec<i64>> = Vec::new();
        for row in &rows {
            let f = Fields::of(row, "document_texts");
            let ordinal = f.int("ordinal")?;
            match stretches.last_mut() {
                Some(stretch) if f.int("is_whole")? == 0 => stretch.push(ordinal),
                Some(_) | None => stretches.push(vec![ordinal]),
            }
        }
        Ok(stretches)
    }

    /// The texts at these places, the latest first.
    async fn stretch(
        &mut self,
        project: i64,
        document: i64,
        places: &[i64],
    ) -> StoreResult<Vec<(i64, Stored)>> {
        let statement = sqlx::query(
            "SELECT t.ordinal, t.plain, t.packed, v.size FROM document_texts t \
             JOIN document_versions v ON v.project_id = t.project_id \
                 AND v.document_id = t.document_id AND v.ordinal = t.ordinal \
             WHERE t.project_id = ?1 AND t.document_id = ?2 \
             AND t.ordinal IN (SELECT value FROM json_each(?3)) ORDER BY t.ordinal DESC",
        );
        let statement = statement.bind(project).bind(document);
        let rows = self.all(statement.bind(json(places)?)).await?;
        let texts = rows.iter().map(|row| {
            let ordinal = Fields::of(row, "document_texts").int("ordinal")?;
            Ok((ordinal, stored(row)?))
        });
        texts.collect()
    }

    /// The latest text of a document that waits to be packed.
    async fn waiting(&mut self, project: i64, document: i64) -> StoreResult<Option<Waiting>> {
        let statement = sqlx::query(
            "SELECT t.ordinal, t.plain, (SELECT MIN(n.ordinal) FROM document_texts n \
                 WHERE n.project_id = ?1 AND n.document_id = ?2 AND n.ordinal > t.ordinal) AS next \
             FROM document_texts t \
             WHERE t.project_id = ?1 AND t.document_id = ?2 AND t.plain IS NOT NULL \
             AND t.ordinal < (SELECT MAX(l.ordinal) FROM document_texts l \
                 WHERE l.project_id = ?1 AND l.document_id = ?2) \
             ORDER BY t.ordinal DESC LIMIT 1",
        );
        let row = self
            .optional(statement.bind(project).bind(document))
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let f = Fields::of(&row, "document_texts");
        let (ordinal, next) = (f.int("ordinal")?, f.int("next")?);
        let text = f.text("plain")?;
        let later = self.text_at(project, document, next).await?;
        Ok(later.map(|later| Waiting {
            ordinal,
            text,
            next,
            later,
        }))
    }

    /// Puts `packed` in place of the plain text at `ordinal`; false when that is packed or gone, or when
    /// another text than the one at `next` follows it by now.
    async fn put_packed(
        &mut self,
        (project, document): (i64, i64),
        (ordinal, next): (i64, i64),
        packed: Packed,
    ) -> StoreResult<bool> {
        // Deleted and stored again rather than changed: SQLite leaves the page of a long text as good as empty
        // when the text gets short where it stands.
        let statement = sqlx::query(
            "DELETE FROM document_texts \
             WHERE project_id = ?1 AND document_id = ?2 AND ordinal = ?3 AND plain IS NOT NULL \
             AND (SELECT MIN(n.ordinal) FROM document_texts n \
                 WHERE n.project_id = ?1 AND n.document_id = ?2 AND n.ordinal > ?3) = ?4",
        );
        let statement = statement.bind(project).bind(document).bind(ordinal);
        if self.run(statement.bind(next)).await? == 0 {
            return Ok(false);
        }
        let statement = sqlx::query(
            "INSERT INTO document_texts (project_id, document_id, ordinal, is_whole, packed) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
        );
        let statement = statement.bind(project).bind(document).bind(ordinal);
        let statement = statement.bind(packed.is_whole());
        self.run(statement.bind(packed.into_bytes())).await?;
        Ok(true)
    }
}

#[async_trait]
impl HistoryPacking for SqliteStore {
    async fn pack_history(&self, project: ProjectId, document: DocumentId) -> StoreResult<()> {
        let (project, document) = (int(project.get())?, int(document.get())?);
        loop {
            let mut reading = SqliteTx::reading_on(&self.pool).await?;
            let waiting = reading.waiting(project, document).await?;
            drop(reading);
            let Some(waiting) = waiting else {
                return Ok(());
            };
            let places = (waiting.ordinal, waiting.next);
            let packed = aside(move || {
                // The last one in each row of places, whichever of them were erased.
                if waiting.ordinal / WHOLE_EVERY != waiting.next / WHOLE_EVERY {
                    Packed::whole(&waiting.text)
                } else {
                    Packed::earlier(&waiting.text, &waiting.later)
                }
            })
            .await?;
            let mut tx = SqliteTx::writing_on(&self.pool).await?;
            if !tx.put_packed((project, document), places, packed).await? {
                return Ok(());
            }
            Box::new(tx).commit().await?;
        }
    }
}
