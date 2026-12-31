//! Facts and texts that were asked for by their digests.

use std::collections::BTreeMap;

use rusqlite::{Connection, TransactionBehavior, params};
use yw_code_model::digest::Digest;
use yw_code_model::facts::CanonicalFacts;
use yw_code_model::publication::{
    ArchiveError, AskedKind, FactsPart, MOST_PART_BYTES, PartText, Receipt, TextPart,
};

use super::arrival::{Arrival, Guard, name_of};
use super::failure::Outcome;
use crate::codec::Hash;
use crate::facts::Encoded;
use crate::packed::{pack as deflate, unpack_bytes};
use crate::texts;

/// The parts that a pack brought, by the digest of the whole.
pub(super) struct Sent {
    kind: AskedKind,
    wholes: BTreeMap<Digest, Vec<Part>>,
}

struct Part {
    part: u32,
    parts: u32,
    text: Vec<u8>,
}

impl Sent {
    pub(super) fn facts(parts: &[FactsPart]) -> Self {
        let parts = parts
            .iter()
            .map(|part| (part.facts, part.part, part.parts, part.text.as_bytes()));
        Self::of(AskedKind::Facts, parts)
    }

    pub(super) fn texts(parts: &[TextPart]) -> Self {
        let parts = parts
            .iter()
            .map(|part| (part.content, part.part, part.parts, part.text.as_bytes()));
        Self::of(AskedKind::Texts, parts)
    }

    fn of<'a>(kind: AskedKind, parts: impl Iterator<Item = (Digest, u32, u32, &'a [u8])>) -> Self {
        let mut wholes: BTreeMap<Digest, Vec<Part>> = BTreeMap::new();
        for (digest, part, parts, text) in parts {
            wholes.entry(digest).or_default().push(Part {
                part,
                parts,
                text: text.to_vec(),
            });
        }
        Self { kind, wholes }
    }
}

/// Facts or a text with everything that is written of it.
enum Whole {
    /// Boxed, since the rows of facts take much more room.
    Facts(Box<Encoded>),
    Text {
        digest: Digest,
        length: usize,
        deflated: Vec<u8>,
    },
}

impl Whole {
    /// Puts parts together, and checks that they are what their digest names.
    fn of(kind: AskedKind, digest: Digest, parts: Vec<Part>) -> Outcome<Self> {
        match kind {
            AskedKind::Facts => {
                let refused = || ArchiveError::Facts { digest };
                let parts = parts
                    .into_iter()
                    .map(|part| {
                        Ok(FactsPart {
                            facts: digest,
                            part: part.part,
                            parts: part.parts,
                            text: String::from_utf8(part.text).map_err(|_| refused())?,
                        })
                    })
                    .collect::<Outcome<Vec<_>>>()?;
                let canonical = CanonicalFacts::join(&parts).map_err(|_| refused())?;
                let facts = canonical.facts().map_err(|_| refused())?;
                let encoded = Encoded::of(&facts).map_err(|_| refused())?;
                Ok(Self::Facts(Box::new(encoded)))
            }
            AskedKind::Texts => {
                let parts: Vec<TextPart> = parts
                    .into_iter()
                    .map(|part| TextPart {
                        content: digest,
                        part: part.part,
                        parts: part.parts,
                        text: PartText::Bytes(part.text),
                    })
                    .collect();
                let (_, text) =
                    TextPart::join(&parts).map_err(|_| ArchiveError::Text { digest })?;
                Ok(Self::Text {
                    digest,
                    length: text.len(),
                    deflated: deflate(&text)?,
                })
            }
        }
    }

    fn length(&self) -> usize {
        match self {
            Self::Facts(encoded) => encoded.length,
            Self::Text { length, .. } => *length,
        }
    }

    fn put(&self, db: &Connection, shelf: i64) -> rusqlite::Result<()> {
        match self {
            Self::Facts(encoded) => {
                encoded.put(db, shelf)?;
            }
            Self::Text {
                digest, deflated, ..
            } => {
                texts::put(db, shelf, *digest, deflated)?;
            }
        }
        Ok(())
    }
}

/// Keeps what a pack brought. What came whole is put on the shelf; of the rest the parts wait for the
/// others.
pub(super) fn receive(
    db: &mut Connection,
    arrival: &Arrival,
    sent: Sent,
    guard: Guard<'_>,
) -> Outcome<Receipt> {
    let kind = sent.kind;
    let mut wholes = Vec::new();
    let mut partial = Vec::new();
    for (digest, parts) in sent.wholes {
        if !is_named(db, arrival, kind, digest)? {
            return Err(ArchiveError::NotAsked { digest }.into());
        }
        if is_there(db, arrival.shelf, kind, digest)? {
            continue;
        }
        let is_whole = parts
            .first()
            .is_some_and(|first| usize::try_from(first.parts).is_ok_and(|all| all <= parts.len()));
        if is_whole {
            wholes.push((digest, Whole::of(kind, digest, parts)?));
        } else {
            let deflated = parts
                .into_iter()
                .map(|part| Ok((deflate(&part.text)?, part)))
                .collect::<Outcome<Vec<_>>>()?;
            partial.push((digest, deflated));
        }
    }

    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    guard(&writing)?;
    let mut was_there = true;
    for (digest, whole) in &wholes {
        if !is_there(&writing, arrival.shelf, kind, *digest)? {
            was_there = false;
            arrival.count_bytes(&writing, whole.length())?;
            whole.put(&writing, arrival.shelf)?;
        }
    }
    for (digest, parts) in &partial {
        for (deflated, part) in parts {
            if keep_part(&writing, arrival.view, kind, *digest, part, deflated)? {
                was_there = false;
                arrival.count_bytes(&writing, part.text.len())?;
            }
        }
    }
    writing.commit()?;

    // Whoever brings the last part puts all of them together. When that is broken off, the digest is
    // asked for still, and any part of it that comes once more does the same.
    for (digest, _) in partial {
        join(db, arrival, kind, digest, guard)?;
    }
    Ok(Receipt { was_there })
}

fn is_named(
    db: &Connection,
    arrival: &Arrival,
    kind: AskedKind,
    digest: Digest,
) -> rusqlite::Result<bool> {
    db.prepare_cached("SELECT 1 FROM named WHERE view = ?1 AND kind = ?2 AND digest = ?3")?
        .exists(params![arrival.view, name_of(kind), Hash(digest)])
}

/// Whether a shelf has facts or a text.
pub(super) fn is_there(
    db: &Connection,
    shelf: i64,
    kind: AskedKind,
    digest: Digest,
) -> rusqlite::Result<bool> {
    db.prepare_cached(match kind {
        AskedKind::Facts => "SELECT 1 FROM facts WHERE shelf = ?1 AND digest = ?2",
        AskedKind::Texts => "SELECT 1 FROM texts WHERE shelf = ?1 AND digest = ?2",
    })?
    .exists(params![shelf, Hash(digest)])
}

/// Keeps a part, and says whether it was not there. The last word on a part and on the number of parts
/// counts.
fn keep_part(
    db: &Connection,
    view: i64,
    kind: AskedKind,
    digest: Digest,
    part: &Part,
    deflated: &[u8],
) -> rusqlite::Result<bool> {
    let whole = params![
        view,
        name_of(kind),
        Hash(digest),
        part.part,
        part.parts,
        deflated
    ];
    let is_there = db
        .prepare_cached(
            "SELECT 1 FROM parts WHERE view = ?1 AND kind = ?2 AND digest = ?3 AND part = ?4
                AND parts = ?5 AND text = ?6",
        )?
        .exists(whole)?;
    if is_there {
        return Ok(false);
    }
    db.prepare_cached(
        "DELETE FROM parts WHERE view = ?1 AND kind = ?2 AND digest = ?3
            AND (part = ?4 OR parts <> ?5)",
    )?
    .execute(params![
        view,
        name_of(kind),
        Hash(digest),
        part.part,
        part.parts
    ])?;
    db.prepare_cached("INSERT INTO parts VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?
        .execute(whole)?;
    Ok(true)
}

/// Puts the parts of a digest together when all of them are there. When they are not what the digest
/// names, all of them go, so that the right ones can come.
fn join(
    db: &mut Connection,
    arrival: &Arrival,
    kind: AskedKind,
    digest: Digest,
    guard: Guard<'_>,
) -> Outcome<()> {
    let hash = Hash(digest);
    let of = params![arrival.view, name_of(kind), hash];
    let is_whole = db
        .prepare_cached(
            "SELECT 1 FROM parts WHERE view = ?1 AND kind = ?2 AND digest = ?3
                GROUP BY parts HAVING count(*) = parts",
        )?
        .exists(of)?;
    if !is_whole {
        return Ok(());
    }
    let deflated = db
        .prepare_cached(
            "SELECT part, parts, text FROM parts WHERE view = ?1 AND kind = ?2 AND digest = ?3",
        )?
        .query_map(of, |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<Vec<(u32, u32, Vec<u8>)>>>()?;
    let all = deflated.first().map(|(_, parts, _)| *parts);
    if u32::try_from(deflated.len()).ok() != all {
        // Somebody else has put them together meanwhile.
        return Ok(());
    }
    let parts = deflated
        .into_iter()
        .map(|(part, parts, deflated)| {
            let text = unpack_bytes(&deflated, MOST_PART_BYTES)?;
            Ok(Part { part, parts, text })
        })
        .collect::<Outcome<Vec<_>>>()?;
    let whole = Whole::of(kind, digest, parts);

    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    guard(&writing)?;
    if let Ok(whole) = &whole {
        whole.put(&writing, arrival.shelf)?;
    }
    writing.execute(
        "DELETE FROM parts WHERE view = ?1 AND kind = ?2 AND digest = ?3",
        of,
    )?;
    writing.commit()?;
    whole.map(drop)
}
