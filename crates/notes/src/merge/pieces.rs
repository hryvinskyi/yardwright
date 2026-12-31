//! A text as pieces that are changed whole, and which of them became which.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::{Text, bare};
use crate::lines::{Hunk, Numbers, hunks, same, settle};
use crate::note::PartKind;
use crate::paragraph::ParagraphKind;
use crate::place::Span;

/// An item of a list.
pub(super) const ITEM: Kind = Kind::Paragraph(ParagraphKind::Item);

/// What a piece is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// With its level.
    Heading(u8),
    Paragraph(ParagraphKind),
    Mark,
    Rule,
    /// The name of the block above, on a line of its own.
    Label,
    /// A line that says where links lead.
    Definition,
}

impl Kind {
    /// What a line is that belongs to no heading and to no paragraph.
    fn of_line(line: &str) -> Self {
        let line = line.trim();
        if line.starts_with('^') {
            Self::Label
        } else if line.starts_with('[') {
            Self::Definition
        } else {
            Self::Rule
        }
    }
}

/// Numbers for lines and for pieces: those that say the same have the same one.
#[derive(Default)]
pub(super) struct Numbering<'t> {
    lines: Numbers<'t>,
    pieces: HashMap<Vec<usize>, usize>,
}

impl<'t> Numbering<'t> {
    fn of_piece(&mut self, lines: &[&'t str]) -> usize {
        let lines = lines.iter().map(|line| self.lines.of(line)).collect();
        let next = self.pieces.len();
        *self.pieces.entry(lines).or_insert(next)
    }
}

/// Lines that are changed as one; the empty lines around them are no part of it.
#[derive(Debug, Clone)]
pub(super) struct Piece {
    pub(super) kind: Kind,
    /// What it says, whatever ends its lines.
    pub(super) number: usize,
    lines: Range<usize>,
    /// Its lines that are not empty.
    said: Range<usize>,
}

/// The text behind the metadata, by its pieces and by its lines.
pub(super) struct Pieces<'t> {
    /// Each line without its end.
    pub(super) lines: Vec<&'t str>,
    /// Where each line begins, and where the last one ends.
    starts: Vec<usize>,
    pub(super) all: Vec<Piece>,
    /// The lines that are not empty: which of them say the same.
    said: Vec<usize>,
    /// The line of each of them.
    line_of: Vec<usize>,
    /// The piece of each of them.
    piece_of: Vec<usize>,
    /// The first piece of a block that somebody began above what stood there before and did not end.
    pub(super) open_from: Option<usize>,
}

impl<'t> Pieces<'t> {
    pub(super) fn of(text: &Text<'t>, numbers: &mut Numbering<'t>) -> Self {
        let mut at = text.body();
        let mut read = Self {
            lines: Vec::new(),
            starts: vec![at],
            all: Vec::new(),
            said: Vec::new(),
            line_of: Vec::new(),
            piece_of: Vec::new(),
            open_from: None,
        };
        for part in &text.note.parts {
            let kind = match part.kind {
                PartKind::Front => continue,
                PartKind::Heading(section) => {
                    let section = text.note.sections.get(section);
                    Some(Kind::Heading(section.map_or(0, |section| section.level)))
                }
                PartKind::Paragraph(number) => {
                    let paragraph = text.note.paragraphs.get(number);
                    paragraph.map(|paragraph| Kind::Paragraph(paragraph.kind))
                }
                PartKind::Mark => Some(Kind::Mark),
                PartKind::Rest => None,
            };
            let first = read.lines.len();
            let lines = Span::new(at, part.span.end).of(text.text);
            for line in lines.split_inclusive('\n') {
                at += line.len();
                read.lines.push(bare(line));
                read.starts.push(at);
            }
            if let Some(kind) = kind {
                read.add(kind, first..read.lines.len(), numbers);
                continue;
            }
            for number in first..read.lines.len() {
                let line = read.lines.get(number).copied().unwrap_or_default();
                if !is_empty(line) {
                    read.add(Kind::of_line(line), number..number + 1, numbers);
                }
            }
        }
        read
    }

    /// Adds the piece of the next `lines`.
    fn add(&mut self, kind: Kind, lines: Range<usize>, numbers: &mut Numbering<'t>) {
        let words = self.lines.get(lines.clone()).unwrap_or_default();
        let number = numbers.of_piece(words);
        let first = self.said.len();
        for (line, words) in lines.clone().zip(words) {
            if !is_empty(words) {
                self.said.push(numbers.lines.of(words));
                self.line_of.push(line);
                self.piece_of.push(self.all.len());
            }
        }
        self.all.push(Piece {
            kind,
            number,
            lines,
            said: first..self.said.len(),
        });
    }

    /// The numbers of what `pieces` say.
    pub(super) fn say(&self, pieces: &Range<usize>) -> impl DoubleEndedIterator<Item = usize> {
        let pieces = self.all.get(pieces.clone()).unwrap_or_default();
        pieces.iter().map(|piece| piece.number)
    }

    fn kinds(&self, pieces: &Range<usize>) -> impl DoubleEndedIterator<Item = Kind> {
        let pieces = self.all.get(pieces.clone()).unwrap_or_default();
        pieces.iter().map(|piece| piece.kind)
    }

    /// How many names of the block above `pieces` begin with.
    fn names_from(&self, pieces: &Range<usize>) -> usize {
        let is_name = |kind: &Kind| *kind == Kind::Label;
        self.kinds(pieces).take_while(is_name).count()
    }

    /// The lines of a piece.
    pub(super) fn lines_of(&self, piece: usize) -> &[&'t str] {
        let lines = self.all.get(piece).map(|piece| piece.lines.clone());
        let lines = lines.and_then(|lines| self.lines.get(lines));
        lines.unwrap_or_default()
    }

    /// The first line of a piece; the end of the lines for the piece behind the last one.
    pub(super) fn start(&self, piece: usize) -> usize {
        self.all
            .get(piece)
            .map_or(self.lines.len(), |piece| piece.lines.start)
    }

    /// The line behind the piece before this one.
    pub(super) fn end_before(&self, piece: usize) -> usize {
        let above = piece.checked_sub(1).and_then(|above| self.all.get(above));
        above.map_or(0, |above| above.lines.end)
    }

    /// The empty lines above a piece; those at the end of the text for the piece behind the last one.
    pub(super) fn gap(&self, piece: usize) -> &[&'t str] {
        let lines = self.end_before(piece)..self.start(piece);
        self.lines.get(lines).unwrap_or_default()
    }

    pub(super) fn span_of_lines(&self, lines: &Range<usize>) -> Span {
        let start = |line: usize| self.starts.get(line).copied().unwrap_or_default();
        Span::new(start(lines.start), start(lines.end))
    }

    /// Where `pieces` stand; no pieces are the place before the one with that number.
    pub(super) fn span(&self, pieces: &Range<usize>) -> Span {
        let first = self.start(pieces.start);
        let end = if pieces.is_empty() {
            first
        } else {
            self.end_before(pieces.end)
        };
        self.span_of_lines(&(first..end))
    }

    /// The lines of `pieces` that are not empty.
    fn said_in(&self, pieces: &Range<usize>) -> Range<usize> {
        let start = |piece: usize| {
            let piece = self.all.get(piece);
            piece.map_or(self.said.len(), |piece| piece.said.start)
        };
        start(pieces.start)..start(pieces.end)
    }

    fn begins_at(&self, said: usize) -> bool {
        let piece = self.piece_of.get(said).and_then(|&at| self.all.get(at));
        piece.is_none_or(|piece| piece.said.start == said)
    }

    /// Parts each block that somebody opened and did not close: what it took in from below is still what it
    /// was in the text before. `was` says of which piece there each line is.
    fn part_open_blocks(
        &mut self,
        base: &Pieces<'t>,
        was: &[Option<usize>],
        numbers: &mut Numbering<'t>,
    ) {
        for piece in std::mem::take(&mut self.all) {
            let lines = was.get(piece.said.clone()).unwrap_or_default();
            // One fence is like another: it does not tell of which block it was.
            let mut known = piece.said.clone().filter_map(|said| {
                let line = self.lines.get(*self.line_of.get(said)?)?.trim_start();
                let is_fence = line.starts_with("```") || line.starts_with("~~~");
                was.get(said).copied().flatten().filter(|_| !is_fence)
            });
            let first = known.next();
            let is_open = matches!(
                piece.kind,
                Kind::Paragraph(ParagraphKind::Code | ParagraphKind::Html)
            ) && lines.last().is_some_and(Option::is_some)
                && known.any(|of| Some(of) != first);
            if is_open {
                self.open_from.get_or_insert(self.all.len());
                for (of, said) in runs(lines) {
                    let said = piece.said.start + said.start..piece.said.start + said.end;
                    let kind = of.and_then(|of| base.all.get(of)).map(|piece| piece.kind);
                    self.keep(kind.unwrap_or(piece.kind), said, numbers);
                }
            } else {
                self.all.push(piece);
            }
        }
        for (number, piece) in self.all.iter().enumerate() {
            for of in self
                .piece_of
                .iter_mut()
                .take(piece.said.end)
                .skip(piece.said.start)
            {
                *of = number;
            }
        }
    }

    /// Adds the piece of lines that are read already.
    fn keep(&mut self, kind: Kind, said: Range<usize>, numbers: &mut Numbering<'t>) {
        let line = |said: usize| self.line_of.get(said).copied().unwrap_or_default();
        let lines = line(said.start)..line(said.end - 1) + 1;
        let words = self.lines.get(lines.clone()).unwrap_or_default();
        let number = numbers.of_piece(words);
        self.all.push(Piece {
            kind,
            number,
            lines,
            said,
        });
    }
}

/// Whether Markdown takes the line for an empty one.
fn is_empty(line: &str) -> bool {
    line.trim_matches([' ', '\t', '\r']).is_empty()
}

/// Lines by the piece that they were of; new ones between two lines of a piece are of it too.
fn runs(was: &[Option<usize>]) -> Vec<(Option<usize>, Range<usize>)> {
    let mut runs: Vec<(Option<usize>, Range<usize>)> = Vec::new();
    for (at, &of) in was.iter().enumerate() {
        if of.is_some() && matches!(runs.as_slice(), [.., (above, _), (None, _)] if *above == of) {
            runs.pop();
        }
        match runs.last_mut() {
            Some((last, run)) if *last == of => run.end = at + 1,
            Some(_) | None => runs.push((of, at..at + 1)),
        }
    }
    runs
}

/// Pieces of the text that both came from, and those that one side has for them. No pieces are the place
/// before the piece with that number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Change {
    pub(super) pieces: Range<usize>,
    came: Range<usize>,
    /// Whether the first and the last of those that came have a line of what they came for.
    is_kin: bool,
}

/// What one side made of the text that both came from.
pub(super) struct Side<'t> {
    pub(super) read: Pieces<'t>,
    pub(super) changes: Vec<Change>,
    /// For each place between pieces, the pieces that came there.
    places: Vec<Range<usize>>,
}

/// Both sides, each as its changes of `base`.
pub(super) fn sides<'t>(
    base: &Pieces<'t>,
    [mine, theirs]: [Pieces<'t>; 2],
    numbers: &mut Numbering<'t>,
) -> [Side<'t>; 2] {
    let mut read = |mut read: Pieces<'t>| {
        let changes = changes(base, &mut read, numbers);
        (read, changes)
    };
    let (mine, theirs) = (read(mine), read(theirs));
    let of_mine = parted((&mine.0, &mine.1), (&theirs.0, &theirs.1));
    let of_theirs = parted((&theirs.0, &theirs.1), (&mine.0, &mine.1));
    let mine_named = with_blocks(base, (&mine.0, &of_mine), (&theirs.0, &of_theirs));
    let theirs_named = with_blocks(base, (&theirs.0, &of_theirs), (&mine.0, &of_mine));
    [(mine.0, mine_named), (theirs.0, theirs_named)].map(|(read, changes)| Side {
        places: places(base.all.len(), &changes),
        read,
        changes,
    })
}

impl Side<'_> {
    /// The pieces that stand here for `pieces` of the text that both came from.
    pub(super) fn pieces_for(&self, pieces: &Range<usize>) -> Range<usize> {
        let place = |at: usize| self.places.get(at).cloned().unwrap_or_default();
        if pieces.is_empty() {
            place(pieces.start)
        } else {
            place(pieces.start).end..place(pieces.end).start
        }
    }
}

/// What became of the pieces of `base` in the text `read`.
fn changes<'t>(
    base: &Pieces<'t>,
    read: &mut Pieces<'t>,
    numbers: &mut Numbering<'t>,
) -> Vec<Change> {
    let mut hunks = lines_of(base, read);
    settle(&mut hunks, &base.said, &read.said, |hunk: &Hunk| {
        let is_whole = |pieces: &Pieces<'_>, said: &Range<usize>| {
            pieces.begins_at(said.start) && pieces.begins_at(said.end)
        };
        is_whole(base, &hunk.old) && is_whole(read, &hunk.new)
    });
    let same: Vec<_> = same(&hunks, base.said.len()).collect();
    let mut was = vec![None; read.said.len()];
    for &(old, new) in &same {
        if let Some(was) = was.get_mut(new) {
            *was = base.piece_of.get(old).copied();
        }
    }
    read.part_open_blocks(base, &was, numbers);

    // Pieces that have a line in common, and all between them.
    let mut kin: Vec<Change> = Vec::new();
    for (old, new) in same {
        let (Some(&old), Some(&new)) = (base.piece_of.get(old), read.piece_of.get(new)) else {
            continue;
        };
        match kin.last_mut() {
            Some(last) if old < last.pieces.end || new < last.came.end => {
                last.pieces.end = old + 1;
                last.came.end = new + 1;
            }
            Some(_) | None => kin.push(Change {
                pieces: old..old + 1,
                came: new..new + 1,
                is_kin: true,
            }),
        }
    }
    let end = (base.all.len(), read.all.len());
    kin.push(Change {
        pieces: end.0..end.0,
        came: end.1..end.1,
        is_kin: true,
    });
    let mut changes = Vec::new();
    let mut at = (0, 0);
    for one in kin {
        let (pieces, came) = (at.0..one.pieces.start, at.1..one.came.start);
        changes.extend(strangers(pieces, came, base, read));
        at = (one.pieces.end, one.came.end);
        let is_same = one.pieces.len() == 1
            && one.came.len() == 1
            && base.say(&one.pieces).eq(read.say(&one.came));
        if !is_same && !one.pieces.is_empty() {
            changes.push(one);
        }
    }
    changes
}

/// The lines that are others, looked for only in the pieces that are others: a line such as a fence stands in
/// many pieces, and does not tell which of them is which.
fn lines_of(base: &Pieces<'_>, read: &Pieces<'_>) -> Vec<Hunk> {
    let numbers =
        |pieces: &Pieces<'_>| -> Vec<usize> { pieces.say(&(0..pieces.all.len())).collect() };
    let mut lines = Vec::new();
    for hunk in hunks(&numbers(base), &numbers(read)) {
        let (old, new) = (base.said_in(&hunk.old), read.said_in(&hunk.new));
        let said = |pieces: &Pieces<'_>, said: &Range<usize>| {
            pieces
                .said
                .get(said.clone())
                .map(<[_]>::to_vec)
                .unwrap_or_default()
        };
        let within = hunks(&said(base, &old), &said(read, &new));
        lines.extend(within.into_iter().map(|hunk| Hunk {
            old: old.start + hunk.old.start..old.start + hunk.old.end,
            new: new.start + hunk.new.start..new.start + hunk.new.end,
        }));
    }
    lines
}

/// Pieces that have no line in common with those that came for them: each is a change of its own where they
/// only went, or where one of the same kind stands for each.
fn strangers(
    pieces: Range<usize>,
    came: Range<usize>,
    base: &Pieces<'_>,
    read: &Pieces<'_>,
) -> Vec<Change> {
    if came.is_empty() {
        let gone = pieces.map(|piece| Change {
            pieces: piece..piece + 1,
            came: came.clone(),
            is_kin: false,
        });
        return gone.collect();
    }
    if !pieces.is_empty() && base.kinds(&pieces).eq(read.kinds(&came)) {
        let each = pieces.zip(came).map(|(was, is)| Change {
            pieces: was..was + 1,
            came: is..is + 1,
            is_kin: false,
        });
        return each.collect();
    }
    vec![Change {
        pieces,
        came,
        is_kin: false,
    }]
}

/// The changes of one side, in which what the other side put beside a changed piece as well is a change of its
/// own: nothing in one text alone tells it from what became of the piece. So are the names of the block above,
/// where the other side put something below that block.
fn parted(
    (read, changes): (&Pieces<'_>, &[Change]),
    (other, theirs): (&Pieces<'_>, &[Change]),
) -> Vec<Change> {
    let put: HashMap<usize, &Range<usize>> = theirs
        .iter()
        .filter(|change| change.pieces.is_empty())
        .map(|change| (change.pieces.start, &change.came))
        .collect();
    let said = |at: usize| -> Vec<usize> {
        put.get(&at)
            .map_or_else(Vec::new, |came| other.say(came).collect())
    };
    let mut parted: Vec<Change> = Vec::new();
    let mut add = |one: Change| match parted.last_mut() {
        Some(last) if last.pieces == one.pieces && one.pieces.is_empty() => {
            last.came.end = one.came.end;
        }
        Some(_) | None => parted.push(one),
    };
    for change in changes.iter().cloned() {
        if change.pieces.is_empty() || change.is_kin {
            add(change);
            continue;
        }
        let Change { pieces, came, .. } = change;
        // What came beyond a piece for each that went.
        let more = came.len().saturating_sub(pieces.len());
        let is: Vec<usize> = read.say(&came).collect();
        let is_same = |(one, other): &(&usize, &usize)| one == other;

        let above = said(pieces.start);
        let mut heads = is.iter().zip(&above).take_while(is_same).count();
        let below = said(pieces.end);
        let behind = is.get(heads..).unwrap_or_default();
        let mut tails = behind
            .iter()
            .rev()
            .zip(below.iter().rev())
            .take_while(is_same)
            .count();
        // The last of what the other side put above, wherever it stands among what came beyond, and the first
        // of what it put below.
        let left = more.saturating_sub(tails);
        let known: HashSet<_> = above.iter().collect();
        let last = is.iter().take(left).rposition(|one| known.contains(one));
        heads = last.map_or(heads, |last| heads.max(last + 1));
        if !above.is_empty() {
            heads += read.names_from(&(came.start + heads..came.end));
        }
        let left = (is.len() - more.saturating_sub(heads)).max(heads);
        let known: HashSet<_> = below.iter().collect();
        let first = is.iter().skip(left).position(|one| known.contains(one));
        tails = first.map_or(tails, |first| tails.max(is.len() - left - first));
        tails = tails.min(is.len() - heads);
        let rest = came.start + heads..came.end;
        let of = rest.start..rest.end - tails;

        let one = |pieces: Range<usize>, came: Range<usize>| Change {
            pieces,
            came,
            is_kin: false,
        };
        if heads > 0 {
            add(one(pieces.start..pieces.start, came.start..rest.start));
        }
        let end = pieces.end;
        add(one(pieces, of.clone()));
        if tails > 0 {
            add(one(end..end, of.end..came.end));
        }
    }
    parted
}

/// The changes of one side, in which the name that it gave to a block is a change of that block where the
/// other side has it no more: behind another block it would name that one.
fn with_blocks(
    base: &Pieces<'_>,
    (read, changes): (&Pieces<'_>, &[Change]),
    (other, theirs): (&Pieces<'_>, &[Change]),
) -> Vec<Change> {
    let blocks = Blocks::of(base, [(read, changes), (other, theirs)]);
    let mut named: Vec<Change> = Vec::with_capacity(changes.len());
    for change in changes {
        let place = change.pieces.start;
        let names = read.names_from(&change.came);
        if names == 0 || !blocks.is_gone_above(place) {
            named.push(change.clone());
            continue;
        }
        let behind = if change.pieces.is_empty() {
            change.came.start + names..change.came.end
        } else {
            change.came.end..change.came.end
        };
        match named.last_mut() {
            Some(last) if last.pieces.end == place => {
                last.pieces.end = change.pieces.end;
                last.came.end = behind.start;
            }
            Some(_) | None => named.push(Change {
                pieces: place - 1..change.pieces.end,
                came: change.came.start - 1..behind.start,
                is_kin: true,
            }),
        }
        if !behind.is_empty() {
            named.push(Change {
                pieces: change.pieces.clone(),
                came: behind,
                is_kin: change.is_kin,
            });
        }
    }
    named
}

/// The blocks of the text that both came from, and what became of them.
struct Blocks<'c, 't> {
    base: &'c Pieces<'t>,
    /// The other side's change of the piece above each place.
    ended: HashMap<usize, &'c Change>,
    /// Both texts, each with the pieces that came to each place.
    sides: [(&'c Pieces<'t>, Vec<Range<usize>>); 2],
    /// For each piece the first of the items that stand one below the other down to it.
    lists: Vec<usize>,
}

impl<'c, 't> Blocks<'c, 't> {
    /// Of the text `base` and both sides, the one that gave the names first.
    fn of(base: &'c Pieces<'t>, sides: [(&'c Pieces<'t>, &'c [Change]); 2]) -> Self {
        let [_, (_, theirs)] = sides;
        let ended = theirs.iter().filter(|one| !one.pieces.is_empty());
        let mut first = 0;
        let lists = base.all.iter().enumerate().map(|(at, piece)| {
            if piece.kind != ITEM {
                first = at + 1;
            }
            first
        });
        Self {
            base,
            ended: ended.map(|one| (one.pieces.end, one)).collect(),
            sides: sides.map(|(read, changes)| (read, places(base.all.len(), changes))),
            lists: lists.collect(),
        }
    }

    /// Whether the block that ends above the place is no more what a name behind it named.
    fn is_gone_above(&self, place: usize) -> bool {
        let Some(change) = self.ended.get(&place) else {
            return false;
        };
        let Some(was) = self.base.all.get(place - 1).map(|piece| piece.kind) else {
            return false;
        };
        if was == ITEM {
            return !self.has_list_above(place);
        }
        let [_, (other, _)] = &self.sides;
        let last = other.kinds(&change.came).next_back();
        last != Some(was) || change.pieces.len() != change.came.len()
    }

    /// Whether an item that both sides have, or made another one of, still ends at the place, with nothing but
    /// items behind it.
    fn has_list_above(&self, place: usize) -> bool {
        let first = self.lists.get(place - 1).copied().unwrap_or_default();
        for item in (first..place).rev() {
            let came = self.sides.each_ref().map(|(read, places)| {
                let came_to = |at: usize| places.get(at).cloned().unwrap_or_default();
                let is_list = |came: &Range<usize>| read.kinds(came).all(|kind| kind == ITEM);
                let of_it = came_to(item).end..came_to(item + 1).start;
                let is_left = !of_it.is_empty();
                (is_left, is_list(&of_it), is_list(&came_to(item)))
            });
            if came.iter().any(|(_, is_list, _)| !is_list) {
                return false;
            }
            if came.iter().all(|(is_left, ..)| *is_left) {
                return true;
            }
            if came.iter().any(|(_, _, is_list_above)| !is_list_above) {
                return false;
            }
        }
        false
    }
}

/// For each place between `count` pieces, the pieces that came there; what lies inside a change has no such
/// place.
fn places(count: usize, changes: &[Change]) -> Vec<Range<usize>> {
    let mut places = Vec::with_capacity(count + 1);
    let mut changes = changes.iter().peekable();
    let mut at = 0;
    let mut piece = 0;
    while piece <= count {
        let came = changes.next_if(|change| change.pieces == (piece..piece));
        let start = at;
        at = came.map_or(at, |change| change.came.end);
        places.push(start..at);
        if let Some(change) = changes.next_if(|change| change.pieces.start == piece) {
            at = change.came.end;
            places.resize(change.pieces.end, at..at);
            piece = change.pieces.end;
        } else {
            at += 1;
            piece += 1;
        }
    }
    places
}
