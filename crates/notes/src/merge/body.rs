//! The text behind the metadata of two changes, piece by piece.

use std::ops::Range;

use super::pieces::{Kind, Pieces, Side};
use super::{Conflict, Merged, Text, bare};
use crate::change::Replacement;
use crate::lines::Numbers;
use crate::paragraph::ParagraphKind;

pub(super) fn merge(base: &Text<'_>, current: &Text<'_>, other: &Text<'_>, merged: &mut Merged) {
    let mut numbers = Numbers::default();
    let was = Pieces::of(base, &mut numbers);
    let (mine, theirs) = (
        Pieces::of(current, &mut numbers),
        Pieces::of(other, &mut numbers),
    );
    let (mine, theirs) = (Side::of(&was, &mine), Side::of(&was, &theirs));
    // Lines of the current text, and those of the other one that come in their place.
    let mut taken: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for Both {
        pieces,
        is_mine,
        is_theirs,
    } in met(&mine, &theirs)
    {
        if !is_theirs {
            continue;
        }
        let (this, that) = (mine.lines_for(&pieces), theirs.lines_for(&pieces));
        let said = |side: &Side<'_>, lines: &Range<usize>| {
            side.read.lines.get(lines.clone()).map(<[_]>::to_vec)
        };
        if is_mine && said(&mine, &this) == said(&theirs, &that) {
            continue;
        }
        if is_mine && !pieces.is_empty() {
            merged.conflicts.push(Conflict {
                base: was.span(&was.lines_of(&pieces)),
                current: mine.read.span(&this),
                other: theirs.read.span(&that),
            });
            continue;
        }
        let at = if pieces.is_empty() {
            this.end..this.end
        } else {
            this
        };
        match taken.last_mut() {
            Some((above, was_above)) if above.end == at.start && was_above.end == that.start => {
                above.end = at.end;
                was_above.end = that.end;
            }
            Some(_) | None => taken.push((at, that)),
        }
    }
    let changes = taken.iter().map(|(at, that)| Replacement {
        at: mine.read.span(at),
        text: written((current, mine.read), at, (other, theirs.read), that),
    });
    merged.changes.extend(changes);
}

/// Pieces that one of the sides changed, or both.
struct Both {
    pieces: Range<usize>,
    is_mine: bool,
    is_theirs: bool,
}

/// The changes of both sides in their order, those of the same pieces together.
fn met(mine: &Side<'_>, theirs: &Side<'_>) -> Vec<Both> {
    let is_met = |one: &Range<usize>, two: &Range<usize>| {
        one == two || (one.start < two.end && two.start < one.end)
    };
    let mut met = Vec::new();
    let mut mine = mine.changes.iter().map(|change| &change.pieces).peekable();
    let mut theirs = theirs
        .changes
        .iter()
        .map(|change| &change.pieces)
        .peekable();
    loop {
        let order = |pieces: &&Range<usize>| (pieces.start, pieces.end);
        let first = [mine.peek(), theirs.peek()]
            .into_iter()
            .flatten()
            .min_by_key(|pieces| order(pieces));
        let Some(mut pieces) = first.map(|pieces| Range::clone(pieces)) else {
            return met;
        };
        let (mut is_mine, mut is_theirs) = (false, false);
        loop {
            let next = if let Some(next) = mine.next_if(|next| is_met(next, &pieces)) {
                is_mine = true;
                next
            } else if let Some(next) = theirs.next_if(|next| is_met(next, &pieces)) {
                is_theirs = true;
                next
            } else {
                break;
            };
            pieces = pieces.start.min(next.start)..pieces.end.max(next.end);
        }
        met.push(Both {
            pieces,
            is_mine,
            is_theirs,
        });
    }
}

/// The `lines` of the other text as they stand in place of the lines `at` of the current one.
fn written(
    (current, mine): (&Text<'_>, &Pieces),
    at: &Range<usize>,
    (other, theirs): (&Text<'_>, &Pieces),
    lines: &Range<usize>,
) -> String {
    let end = current.line_end();
    let above = at.start.checked_sub(1);
    let was_above = lines.start.checked_sub(1);
    let mut text = String::new();
    let line = |pieces: &Pieces, at: Option<usize>| at.and_then(|at| pieces.lines.get(at).copied());
    // What the other text has beside these lines need not be what stands there now.
    let grows = |above: (&Pieces, Option<usize>), below: (&Pieces, Option<usize>)| {
        let kind = |(pieces, at): (&Pieces, Option<usize>)| at.and_then(|at| pieces.kind_at(at));
        grow_together(kind(above), kind(below))
    };
    if line(mine, above) != line(theirs, was_above) {
        let below = if lines.is_empty() {
            (mine, Some(at.end))
        } else {
            (theirs, Some(lines.start))
        };
        if grows((mine, above), below) {
            text.push_str(end);
        }
    }
    for line in theirs.span(lines).of(other.text).split_inclusive('\n') {
        text.push_str(bare(line));
        text.push_str(end);
    }
    if !lines.is_empty()
        && line(mine, Some(at.end)) != line(theirs, Some(lines.end))
        && grows((theirs, lines.end.checked_sub(1)), (mine, Some(at.end)))
    {
        text.push_str(end);
    }
    let is_last = at.end == mine.lines.len();
    let is_open = !current.text.is_empty() && !current.text.ends_with('\n');
    if is_last && is_open && !text.is_empty() {
        text.truncate(text.len() - end.len());
        if at.is_empty() {
            text.insert_str(0, end);
        }
    }
    text
}

/// Whether a piece takes the lines right below it for its own.
fn grow_together(above: Option<Kind>, below: Option<Kind>) -> bool {
    const ITEM: Kind = Kind::Paragraph(ParagraphKind::Item);
    match (above, below) {
        (None | Some(Kind::Heading | Kind::Mark | Kind::Rest), _)
        | (_, None | Some(Kind::Rest)) => false,
        (Some(above @ Kind::Paragraph(_)), Some(below)) => above != ITEM || below != ITEM,
    }
}
