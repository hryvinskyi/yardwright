//! Where the packs of one kind are gone on with.

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};

use super::{FactsEnd, Pack, PackKind, PackRows, Speaker};
use crate::digest::Digest;
use crate::facts::LocalId;
use crate::names::RelativePath;

/// What came before the next pack of a kind. Its text is what a sender is asked with; whoever takes
/// the packs works it out from them.
///
/// It names the last row and not how many there were, so that a sender finds the next one at once
/// however long the list is.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PackCursor {
    /// The place of the next pack. It is zero for a kind that is asked for by digest.
    pub place: u32,
    /// The last row before it.
    pub passed: Passed,
}

/// The last row that was sent of a kind; none, or no rows, before the first.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Passed {
    /// The file.
    Files(Option<RelativePath>),
    /// How many packages were sent. A list like this has no order but that of its places, and a sender
    /// finds a row by its place.
    Packages(u32),
    /// The same of what documents say of interfaces.
    Interfaces(u32),
    /// The same of gaps.
    Gaps(u32),
    /// The witness, and the last of its files.
    Witnesses(Option<WitnessMark>),
    /// The reference.
    Bindings(Option<EndMark>),
    /// The report, and in it the declaration.
    Observations(Option<(Digest, EndMark)>),
    /// The part of facts.
    Facts(Option<PartMark>),
    /// The part of a text.
    Texts(Option<PartMark>),
}

/// How far the files of a witness were sent.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct WitnessMark {
    /// The witness.
    pub speaker: Speaker,
    /// The last file; none when it covers none.
    pub path: Option<RelativePath>,
}

/// How far that was sent which is said of one reference or declaration.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EndMark {
    /// The file it stands in.
    pub path: RelativePath,
    /// Its id there.
    pub local: LocalId,
    /// How many rows of it were sent.
    pub rows: u32,
}

/// The last part that was sent of texts that are asked for by digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PartMark {
    /// The digest of the whole.
    pub digest: Digest,
    /// The number of the part.
    pub part: u32,
}

impl PackCursor {
    /// What comes before the first pack of a kind.
    pub const fn first(kind: PackKind) -> Self {
        let passed = match kind {
            PackKind::Files => Passed::Files(None),
            PackKind::Packages => Passed::Packages(0),
            PackKind::Interfaces => Passed::Interfaces(0),
            PackKind::Gaps => Passed::Gaps(0),
            PackKind::Witnesses => Passed::Witnesses(None),
            PackKind::Bindings => Passed::Bindings(None),
            PackKind::Observations => Passed::Observations(None),
            PackKind::Facts => Passed::Facts(None),
            PackKind::Texts => Passed::Texts(None),
        };
        Self { place: 0, passed }
    }

    /// What its packs hold.
    pub const fn kind(&self) -> PackKind {
        match self.passed {
            Passed::Files(_) => PackKind::Files,
            Passed::Packages(_) => PackKind::Packages,
            Passed::Interfaces(_) => PackKind::Interfaces,
            Passed::Gaps(_) => PackKind::Gaps,
            Passed::Witnesses(_) => PackKind::Witnesses,
            Passed::Bindings(_) => PackKind::Bindings,
            Passed::Observations(_) => PackKind::Observations,
            Passed::Facts(_) => PackKind::Facts,
            Passed::Texts(_) => PackKind::Texts,
        }
    }

    /// What came before the pack that follows this one; none when no pack can follow, because this one
    /// is empty. `before` is what came before this one.
    pub fn behind(before: Option<&Self>, pack: &Pack) -> Option<Self> {
        let before = before.map(|before| &before.passed);
        let passed = match &pack.rows {
            PackRows::Files(files) => Passed::Files(Some(files.last()?.path.clone())),
            PackRows::Packages(rows) => Passed::Packages(count(before, rows)?),
            PackRows::Interfaces(rows) => Passed::Interfaces(count(before, rows)?),
            PackRows::Gaps(rows) => Passed::Gaps(count(before, rows)?),
            PackRows::Witnesses(rows) => {
                let last = rows.last()?;
                Passed::Witnesses(Some(WitnessMark {
                    speaker: Speaker::of(&last.source),
                    path: last.files.last().map(|file| file.path.clone()),
                }))
            }
            PackRows::Bindings(rows) => {
                let ends = rows.iter().map(|row| (None, &row.reference));
                Passed::Bindings(Some(mark(before, ends)?.1))
            }
            PackRows::Observations(rows) => {
                let ends = rows.iter().map(|row| (Some(row.report), &row.target));
                let (report, mark) = mark(before, ends)?;
                Passed::Observations(Some((report?, mark)))
            }
            PackRows::Facts(parts) => Passed::Facts(parts.last().map(|last| PartMark {
                digest: last.facts,
                part: last.part,
            })),
            PackRows::Texts(parts) => Passed::Texts(parts.last().map(|last| PartMark {
                digest: last.content,
                part: last.part,
            })),
        };
        let is_asked_for = pack.kind().is_asked_for();
        (!pack.rows.is_empty()).then(|| Self {
            place: pack.place.saturating_add(u32::from(!is_asked_for)),
            passed,
        })
    }

    /// Reads the text of a cursor of a kind; none when it is not one.
    pub fn read(kind: PackKind, text: &str) -> Option<Self> {
        let said = URL_SAFE_NO_PAD.decode(text).ok()?;
        let cursor: Self = serde_json::from_slice(&said).ok()?;
        (cursor.kind() == kind).then_some(cursor)
    }
}

/// A text that can stand in an address as it is.
impl fmt::Display for PackCursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let said = serde_json::to_vec(self).map_err(|_| fmt::Error)?;
        f.write_str(&URL_SAFE_NO_PAD.encode(said))
    }
}

/// How many rows of a list were sent with those of a pack; none when it has none.
fn count<T>(before: Option<&Passed>, rows: &[T]) -> Option<u32> {
    let sent = match before {
        Some(Passed::Packages(sent) | Passed::Interfaces(sent) | Passed::Gaps(sent)) => *sent,
        Some(
            Passed::Files(_)
            | Passed::Witnesses(_)
            | Passed::Bindings(_)
            | Passed::Observations(_)
            | Passed::Facts(_)
            | Passed::Texts(_),
        )
        | None => 0,
    };
    let rows = u32::try_from(rows.len()).unwrap_or(u32::MAX);
    (rows > 0).then(|| sent.saturating_add(rows))
}

/// The last end that the rows of a pack are said of, each with its report if it has one, and how many
/// rows of it were sent. Those of the packs before count when this one speaks of nothing else.
fn mark<'a>(
    before: Option<&Passed>,
    ends: impl DoubleEndedIterator<Item = (Option<Digest>, &'a FactsEnd)>,
) -> Option<(Option<Digest>, EndMark)> {
    let mut ends = ends.rev();
    let (report, last) = ends.next()?;
    let mut rows = 1_u32;
    let mut is_only_one = true;
    for (other, end) in ends {
        if (other, &end.path, end.local) != (report, &last.path, last.local) {
            is_only_one = false;
            break;
        }
        rows = rows.saturating_add(1);
    }
    let before = match before {
        Some(Passed::Bindings(Some(mark))) => Some((None, mark)),
        Some(Passed::Observations(Some((report, mark)))) => Some((Some(*report), mark)),
        Some(
            Passed::Files(_)
            | Passed::Packages(_)
            | Passed::Interfaces(_)
            | Passed::Gaps(_)
            | Passed::Witnesses(_)
            | Passed::Bindings(None)
            | Passed::Observations(None)
            | Passed::Facts(_)
            | Passed::Texts(_),
        )
        | None => None,
    };
    if let Some((of, mark)) = before
        && is_only_one
        && (of, &mark.path, mark.local) == (report, &last.path, last.local)
    {
        rows = rows.saturating_add(mark.rows);
    }
    let mark = EndMark {
        path: last.path.clone(),
        local: last.local,
        rows,
    };
    Some((report, mark))
}
