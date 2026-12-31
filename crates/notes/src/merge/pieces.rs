//! A text as pieces that are changed whole, and the pieces that a change touches.

use std::ops::Range;

use super::{Text, bare};
use crate::lines::{Hunk, Numbers, hunks, settle};
use crate::note::PartKind;
use crate::paragraph::ParagraphKind;
use crate::place::Span;

/// What a piece is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Heading,
    Paragraph(ParagraphKind),
    Mark,
    /// A line between them.
    Rest,
}

/// The text behind the metadata, by its pieces and by its lines.
pub(super) struct Pieces {
    /// Which lines are the same as others, whatever ends them.
    pub(super) lines: Vec<usize>,
    /// Where each line begins, and where the last one ends.
    starts: Vec<usize>,
    /// Each piece and its first line.
    pieces: Vec<(Kind, usize)>,
    /// The piece of each line.
    piece_of: Vec<usize>,
}

impl Pieces {
    pub(super) fn of<'t>(text: &Text<'t>, numbers: &mut Numbers<'t>) -> Self {
        let body = text.body();
        let mut read = Self {
            lines: Vec::new(),
            starts: vec![body],
            pieces: Vec::new(),
            piece_of: Vec::new(),
        };
        let mut at = body;
        for part in &text.note.parts {
            let kind = match part.kind {
                PartKind::Front => continue,
                PartKind::Heading(_) => Kind::Heading,
                PartKind::Paragraph(number) => text
                    .note
                    .paragraphs
                    .get(number)
                    .map_or(Kind::Rest, |paragraph| Kind::Paragraph(paragraph.kind)),
                PartKind::Mark => Kind::Mark,
                PartKind::Rest => Kind::Rest,
            };
            let lines = Span::new(at, part.span.end)
                .of(text.text)
                .split_inclusive('\n');
            for (number, line) in lines.enumerate() {
                if number == 0 || kind == Kind::Rest {
                    read.pieces.push((kind, read.lines.len()));
                }
                at += line.len();
                read.lines.push(numbers.of(bare(line)));
                read.starts.push(at);
                read.piece_of.push(read.pieces.len() - 1);
            }
        }
        read
    }

    /// How many pieces there are.
    pub(super) fn count(&self) -> usize {
        self.pieces.len()
    }

    /// The first line of a piece; the end of the lines for the piece behind the last one.
    fn first_line(&self, piece: usize) -> usize {
        self.pieces
            .get(piece)
            .map_or(self.lines.len(), |&(_, line)| line)
    }

    /// The piece that begins at `line` or holds it.
    fn piece_at(&self, line: usize) -> usize {
        self.piece_of
            .get(line)
            .copied()
            .unwrap_or(self.pieces.len())
    }

    fn begins_at(&self, line: usize) -> bool {
        self.first_line(self.piece_at(line)) == line
    }

    pub(super) fn kind_at(&self, line: usize) -> Option<Kind> {
        self.pieces
            .get(*self.piece_of.get(line)?)
            .map(|&(kind, _)| kind)
    }

    /// The lines of `pieces`.
    pub(super) fn lines_of(&self, pieces: &Range<usize>) -> Range<usize> {
        self.first_line(pieces.start)..self.first_line(pieces.end)
    }

    pub(super) fn span(&self, lines: &Range<usize>) -> Span {
        let start = |line: usize| self.starts.get(line).copied().unwrap_or_default();
        Span::new(start(lines.start), start(lines.end))
    }
}

/// Pieces of the text that both came from, and the lines that one side has for them. No pieces are the place
/// before the piece with that number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Change {
    pub(super) pieces: Range<usize>,
    lines: Range<usize>,
}

/// What one side made of the text that both came from.
pub(super) struct Side<'p> {
    pub(super) read: &'p Pieces,
    pub(super) changes: Vec<Change>,
    /// For each place between pieces, the lines that came there.
    places: Vec<Range<usize>>,
}

impl<'p> Side<'p> {
    pub(super) fn of(base: &Pieces, read: &'p Pieces) -> Self {
        let mut hunks = hunks(&base.lines, &read.lines);
        settle(&mut hunks, &base.lines, &read.lines, |hunk| {
            let ends = |pieces: &Pieces, lines: &Range<usize>| {
                pieces.begins_at(lines.start) && pieces.begins_at(lines.end)
            };
            ends(base, &hunk.old) && ends(read, &hunk.new)
        });
        let mut wide: Vec<Change> = Vec::new();
        for change in hunks.iter().map(|hunk| widened(hunk, base, read)) {
            match wide.last_mut() {
                Some(last) if change.pieces.start < last.pieces.end => {
                    last.pieces.end = last.pieces.end.max(change.pieces.end);
                    last.lines.end = change.lines.end;
                }
                Some(_) | None => wide.push(change),
            }
        }
        let changes: Vec<_> = wide
            .into_iter()
            .flat_map(|change| parted(change, base, read))
            .collect();
        let places = places(base, &changes);
        Self {
            read,
            changes,
            places,
        }
    }

    /// The lines that stand here for `pieces` of the text that both came from.
    pub(super) fn lines_for(&self, pieces: &Range<usize>) -> Range<usize> {
        let place = |at: usize| self.places.get(at).cloned().unwrap_or_default();
        if pieces.is_empty() {
            place(pieces.start)
        } else {
            place(pieces.start).end..place(pieces.end).start
        }
    }
}

/// The pieces that `hunk` touches. What stands beside a piece without an empty line between them can belong
/// to it, as a line below a paragraph does.
fn widened(hunk: &Hunk, base: &Pieces, read: &Pieces) -> Change {
    let mut first = base.piece_at(hunk.old.start);
    let mut end = if base.begins_at(hunk.old.end) {
        base.piece_at(hunk.old.end)
    } else {
        base.piece_at(hunk.old.end) + 1
    };
    // Two lines that the change left beside each other, by their places in the text that both came from.
    let is_one = |above: usize, was: usize, below: usize| {
        read.piece_at(above) == read.piece_at(below) && read.kind_at(above) == base.kind_at(was)
    };
    let (above, below) = (hunk.old.start.checked_sub(1), hunk.old.end);
    let new = &hunk.new;
    if let Some(was) = above
        && base.begins_at(hunk.old.start)
        && new.start < read.lines.len()
        && is_one(new.start - 1, was, new.start)
        && (!new.is_empty() || base.kind_at(was) == base.kind_at(below))
    {
        first = base.piece_at(was);
    }
    if below < base.lines.len()
        && base.begins_at(below)
        && new.end > 0
        && is_one(new.end, below, new.end - 1)
        && (!new.is_empty() || above.is_some_and(|was| base.kind_at(was) == base.kind_at(below)))
    {
        end = base.piece_at(below) + 1;
    }
    end = end.max(first);
    let lines_before = hunk.old.start.saturating_sub(base.first_line(first));
    let lines_behind = base.first_line(end).saturating_sub(hunk.old.end);
    Change {
        pieces: first..end,
        lines: new.start.saturating_sub(lines_before)..new.end + lines_behind,
    }
}

/// `change` piece by piece, where it only took pieces away or has one of the same kind for each.
fn parted(change: Change, base: &Pieces, read: &Pieces) -> Vec<Change> {
    if change.pieces.len() < 2 {
        return vec![change];
    }
    if change.lines.is_empty() {
        let lines = change.lines;
        let parts = change.pieces.map(|piece| Change {
            pieces: piece..piece + 1,
            lines: lines.clone(),
        });
        return parts.collect();
    }
    let new = read.piece_at(change.lines.start)..read.piece_at(change.lines.end);
    let kind = |pieces: &Pieces, piece: usize| pieces.pieces.get(piece).map(|&(kind, _)| kind);
    let is_even = read.begins_at(change.lines.start)
        && read.begins_at(change.lines.end)
        && new.len() == change.pieces.len()
        && change
            .pieces
            .clone()
            .zip(new.clone())
            .all(|(was, is)| kind(base, was) == kind(read, is));
    if !is_even {
        return vec![change];
    }
    let parts = change.pieces.zip(new).map(|(was, is)| Change {
        pieces: was..was + 1,
        lines: read.first_line(is)..read.first_line(is + 1),
    });
    parts.collect()
}

/// For each place between the pieces of `base`, the lines that came there; what lies inside a change has no
/// such place.
fn places(base: &Pieces, changes: &[Change]) -> Vec<Range<usize>> {
    let mut places = Vec::with_capacity(base.count() + 1);
    let mut changes = changes.iter().peekable();
    let mut line = 0;
    let mut piece = 0;
    while piece <= base.count() {
        let came = changes.next_if(|change| change.pieces == (piece..piece));
        let start = line;
        line = came.map_or(line, |change| change.lines.end);
        places.push(start..line);
        if let Some(change) = changes.next_if(|change| change.pieces.start == piece) {
            line = change.lines.end;
            places.resize(change.pieces.end, line..line);
            piece = change.pieces.end;
        } else {
            line += base.first_line(piece + 1) - base.first_line(piece);
            piece += 1;
        }
    }
    places
}
