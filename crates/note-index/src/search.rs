//! What is found on a shelf, and in which order.

use std::collections::HashMap;
use std::ops::Range;

use rusqlite::{Connection, ToSql, named_params, params};

use crate::asked::Asked;
use crate::error::IndexError;
use crate::index::{Index, shelf_id, words_of};
use crate::numbers;

/// How many documents each way of searching puts forward.
const PUT_FORWARD: usize = 50;

/// How many sections of one document it puts forward, so that a long one leaves room for the others.
const OF_EACH: usize = 6;

/// How many places of a list count in full. A section that stands later in it only comes before those that stand
/// later still: among all that holds one word of a question, hardly any place says something.
const COUNTED: u32 = 30;

/// The constant of reciprocal rank fusion: a section counts `1 / (60 + rank)` in each list it stands in.
const RANK_CONSTANT: f64 = 60.0;

/// How much a place among the words counts against one among the vectors, when the shelf knows every word of
/// the question.
const WORDS_COUNT: f64 = 1.5;

/// What is looked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Query<'a> {
    pub words: &'a str,
    pub vector: Option<Direction<'a>>,
    /// Only in documents with this label.
    pub label: Option<&'a str>,
    /// Only in documents whose path begins so.
    pub within: Option<&'a str>,
}

/// The vector of a question.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Direction<'a> {
    /// The model that made it.
    pub model: &'a str,
    pub numbers: &'a [f32],
    /// The least cosine at which a section answers it. Which one tells an answer from anything else depends on
    /// the model.
    pub least: f64,
}

/// A section that was found.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub document: u64,
    /// The digest of the text it stands in.
    pub text: [u8; 32],
    /// Where it stands in this text, in bytes.
    pub place: Range<usize>,
    pub found: Found,
}

/// By what a section was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Found {
    /// The words of a name of the question stand in it side by side. The index keeps no text, so it cannot say
    /// whether the signs between them are the same.
    pub by_name: bool,
    pub by_words: bool,
    pub by_meaning: bool,
}

#[derive(Default)]
struct Judged {
    names: u32,
    score: f64,
    /// What its late places count. It decides only between sections of one score.
    late: f64,
    found: Found,
}

impl Judged {
    fn stands_at(&mut self, rank: u32, counts: f64) {
        let score = counts / (RANK_CONSTANT + f64::from(rank));
        if rank <= COUNTED {
            self.score += score;
        } else {
            self.late += score;
        }
    }
}

impl Index {
    /// The sections of a shelf that answer a question, the best first.
    ///
    /// Two lists become one by their ranks: the sections in which the words of the question stand, and those
    /// whose vectors lie closest to its vector. The fewer words of the question the shelf knows, the less the
    /// first list counts: what is asked in another language than the documents have meets them by chance. When
    /// the question is nothing but names, the sections that may have them come first.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be read.
    pub fn search(&self, shelf: &str, query: &Query<'_>) -> Result<Vec<Hit>, IndexError> {
        let mut db = self.connect()?;
        let reading = db.transaction()?;
        let Some(shelf) = shelf_id(&reading, shelf)? else {
            return Ok(Vec::new());
        };
        let asked = Asked::of(query.words);
        let mut judged: HashMap<i64, Judged> = HashMap::new();
        for name in &asked.names {
            for section in with_phrases(&reading, shelf, name, query)? {
                let of = judged.entry(section).or_default();
                of.names += 1;
                of.found.by_name = true;
            }
        }
        if !asked.words.is_empty() {
            let known = known_share(&reading, shelf, &asked.words)?;
            let sections = with_phrases(&reading, shelf, &asked.words.join(" OR "), query)?;
            for (rank, section) in (1_u32..).zip(sections) {
                let of = judged.entry(section).or_default();
                of.stands_at(rank, WORDS_COUNT * known * known);
                of.found.by_words = true;
            }
        }
        if let Some(direction) = &query.vector
            && let Some(vector) = numbers::kept(direction.numbers)
        {
            let sections = closest(&reading, shelf, direction, &vector, query)?;
            for (rank, section) in (1_u32..).zip(sections) {
                let of = judged.entry(section).or_default();
                of.stands_at(rank, 1.0);
                of.found.by_meaning = true;
            }
        }
        in_order(&reading, judged)
    }

    /// The documents of a shelf that lie close to one of them by the vectors of `model`, the closest first, each
    /// with the cosine of its closest section to what the document says on the whole. `least` is the cosine from
    /// which on that is close.
    ///
    /// # Errors
    /// [`IndexError`] when the index cannot be read.
    pub fn close_to(
        &self,
        shelf: &str,
        document: u64,
        model: &str,
        least: f64,
        most: usize,
    ) -> Result<Vec<(u64, f64)>, IndexError> {
        let mut db = self.connect()?;
        let reading = db.transaction()?;
        let Some(shelf) = shelf_id(&reading, shelf)? else {
            return Ok(Vec::new());
        };
        let Some(whole) = whole(&reading, shelf, document, model)? else {
            return Ok(Vec::new());
        };
        let mut best: HashMap<u64, f64> = HashMap::new();
        each_vector(&reading, shelf, model, &anything(), |_, other, kept| {
            if other != document
                && let Some(cosine) = numbers::cosine(&whole, kept)
                && cosine >= least
            {
                let known = best.entry(other).or_insert(cosine);
                *known = known.max(cosine);
            }
        })?;
        let mut best: Vec<(u64, f64)> = best.into_iter().collect();
        best.sort_by(|left, right| right.1.total_cmp(&left.1).then(left.0.cmp(&right.0)));
        best.truncate(most);
        Ok(best)
    }
}

/// A query that leaves nothing out.
const fn anything() -> Query<'static> {
    Query {
        words: "",
        vector: None,
        label: None,
        within: None,
    }
}

/// That a document `d` is one in which the query looks.
pub(crate) const LOOKED_IN: &str = "d.shelf = :shelf AND (:label IS NULL OR d.label = :label)
    AND (:within IS NULL OR substr(d.path, 1, length(:within)) = :within)";

/// The sections that one way of searching puts forward.
#[derive(Default)]
struct PutForward {
    sections: Vec<i64>,
    of: HashMap<u64, usize>,
}

impl PutForward {
    /// Takes the next best section, unless its document has enough of them.
    fn take(&mut self, section: i64, document: u64) {
        let count = self.of.entry(document).or_default();
        if *count < OF_EACH {
            *count += 1;
            self.sections.push(section);
        }
    }

    fn is_full(&self) -> bool {
        self.of.len() >= PUT_FORWARD
    }
}

/// The sections that a full-text expression matches, those it fits best first.
fn with_phrases(
    db: &Connection,
    shelf: i64,
    expression: &str,
    query: &Query<'_>,
) -> rusqlite::Result<Vec<i64>> {
    let words = words_of(shelf);
    let mut asked = db.prepare(&format!(
        "SELECT s.id, d.document FROM {words} JOIN sections s ON s.id = {words}.rowid JOIN documents d ON d.id = s.document
            WHERE {words} MATCH :expression AND {LOOKED_IN}
            ORDER BY bm25({words}), s.id"
    ))?;
    let mut found = asked.query(named_params! {
        ":expression": expression, ":shelf": shelf, ":label": query.label, ":within": query.within,
    })?;
    let mut forward = PutForward::default();
    while !forward.is_full()
        && let Some(row) = found.next()?
    {
        forward.take(row.get(0)?, row.get(1)?);
    }
    Ok(forward.sections)
}

/// The share of the words that stand anywhere on the shelf.
fn known_share(db: &Connection, shelf: i64, words: &[String]) -> rusqlite::Result<f64> {
    let table = words_of(shelf);
    let mut asked = db.prepare(&format!(
        "SELECT 1 FROM {table} WHERE {table} MATCH ?1 LIMIT 1"
    ))?;
    let (mut known, mut all) = (0.0, 0.0);
    for word in words {
        all += 1.0;
        if asked.exists([word])? {
            known += 1.0;
        }
    }
    Ok(if all > 0.0 { known / all } else { 0.0 })
}

/// The sections whose vectors lie closest to one, of those that lie close enough.
fn closest(
    db: &Connection,
    shelf: i64,
    direction: &Direction<'_>,
    vector: &[u8],
    query: &Query<'_>,
) -> rusqlite::Result<Vec<i64>> {
    let mut close = Vec::new();
    each_vector(
        db,
        shelf,
        direction.model,
        query,
        |section, document, kept| {
            if let Some(cosine) = numbers::cosine(vector, kept)
                && cosine >= direction.least
            {
                close.push((section, document, cosine));
            }
        },
    )?;
    close.sort_by(|left: &(i64, u64, f64), right| {
        right.2.total_cmp(&left.2).then(left.0.cmp(&right.0))
    });
    let mut forward = PutForward::default();
    for (section, document, _) in close {
        if forward.is_full() {
            break;
        }
        forward.take(section, document);
    }
    Ok(forward.sections)
}

/// Shows `see` the section, the document and the vector of each section in which the query looks.
fn each_vector(
    db: &Connection,
    shelf: i64,
    model: &str,
    query: &Query<'_>,
    mut see: impl FnMut(i64, u64, &[u8]),
) -> rusqlite::Result<()> {
    let mut asked = db.prepare(&format!(
        "SELECT s.id, d.document, v.numbers FROM documents d JOIN sections s ON s.document = d.id
            JOIN vectors v ON v.opening = s.opening AND v.model = :model WHERE {LOOKED_IN}"
    ))?;
    let named: &[(&str, &dyn ToSql)] = named_params! {
        ":model": model, ":shelf": shelf, ":label": query.label, ":within": query.within,
    };
    let mut rows = asked.query(named)?;
    while let Some(row) = rows.next()? {
        see(row.get(0)?, row.get(1)?, row.get_ref(2)?.as_blob()?);
    }
    Ok(())
}

/// The sum of the vectors of a document's sections.
fn whole(
    db: &Connection,
    shelf: i64,
    document: u64,
    model: &str,
) -> rusqlite::Result<Option<Vec<u8>>> {
    let mut asked = db.prepare(
        "SELECT v.numbers FROM documents d JOIN sections s ON s.document = d.id
            JOIN vectors v ON v.opening = s.opening AND v.model = ?3 WHERE d.shelf = ?1 AND d.document = ?2",
    )?;
    let mut rows = asked.query(params![shelf, document, model])?;
    let mut sum: Vec<f32> = Vec::new();
    while let Some(row) = rows.next()? {
        let kept = row.get_ref(0)?.as_blob()?;
        sum.resize(kept.len().max(sum.len()), 0.0);
        for (sum, number) in sum.iter_mut().zip(kept) {
            *sum += f32::from(number.cast_signed());
        }
    }
    Ok(numbers::kept(&sum))
}

/// What was judged, the best first.
fn in_order(db: &Connection, judged: HashMap<i64, Judged>) -> Result<Vec<Hit>, IndexError> {
    let mut asked = db.prepare(
        "SELECT d.document, d.text, d.weight, s.start, s.until FROM sections s
            JOIN documents d ON d.id = s.document WHERE s.id = ?1",
    )?;
    let mut hits = Vec::with_capacity(judged.len());
    for (
        section,
        Judged {
            names,
            score,
            late,
            found,
        },
    ) in judged
    {
        let (weight, hit) = asked.query_row([section], |row| {
            let weight: f64 = row.get(2)?;
            let hit = Hit {
                document: row.get(0)?,
                text: row.get(1)?,
                place: row.get(3)?..row.get(4)?,
                found,
            };
            Ok((weight, hit))
        })?;
        hits.push((names, score * weight, late * weight, section, hit));
    }
    hits.sort_by(|left, right| {
        (right.0.cmp(&left.0))
            .then(right.1.total_cmp(&left.1))
            .then(right.2.total_cmp(&left.2))
            .then(left.3.cmp(&right.3))
    });
    Ok(hits.into_iter().map(|(.., hit)| hit).collect())
}
