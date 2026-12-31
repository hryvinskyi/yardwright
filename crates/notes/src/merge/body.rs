//! The text behind the metadata of two changes, piece by piece.

use std::ops::Range;

use super::pieces::{ITEM, Kind, Numbering, Pieces, Side, sides};
use super::{Conflict, Text, bare};
use crate::change::Replacement;
use crate::lines::{Hunk, hunks};

/// The text behind the metadata after both changes.
pub(super) struct Body<'t> {
    pub(super) changes: Vec<Replacement>,
    pub(super) conflicts: Vec<Conflict>,
    /// Everything that either side changed, as one conflict.
    pub(super) whole: Conflict,
    /// What it consists of, where only reading it again tells whether each piece stays what it is.
    unsure: Option<Expected<'t>>,
}

/// The pieces that a text begins with.
struct Expected<'t> {
    pieces: Vec<ExpectedPiece<'t>>,
    /// Whether it has no more of them.
    are_all: bool,
}

/// The lines of a piece, and what it is in each text that has it.
struct ExpectedPiece<'t> {
    lines: Vec<&'t str>,
    kinds: Vec<Kind>,
}

impl Body<'_> {
    /// Whether each piece is in the `text` that came of the merge what it was in one of the two.
    pub(super) fn is_in<'n>(&self, text: impl FnOnce() -> Text<'n>) -> bool {
        let Some(expected) = &self.unsure else {
            return true;
        };
        let read = Pieces::of(&text(), &mut Numbering::default());
        (!expected.are_all || read.all.len() == expected.pieces.len())
            && expected.pieces.iter().enumerate().all(|(at, piece)| {
                let kind = read.all.get(at).map(|piece| piece.kind);
                read.lines_of(at) == piece.lines && piece.kinds.iter().any(|of| Some(*of) == kind)
            })
    }
}

pub(super) fn merge<'t>(base: &Text<'t>, current: &Text<'t>, other: &Text<'t>) -> Body<'t> {
    let mut numbers = Numbering::default();
    let was = Pieces::of(base, &mut numbers);
    let read = [current, other].map(|text| Pieces::of(text, &mut numbers));
    let [mine, theirs] = sides(&was, read, &mut numbers);

    let conflict = |pieces: &Range<usize>| Conflict {
        base: was.span(pieces),
        current: mine.read.span(&mine.pieces_for(pieces)),
        other: theirs.read.span(&theirs.pieces_for(pieces)),
    };
    let mut conflicts = Vec::new();
    let mut runs = Vec::new();
    let mut next = 0;
    let stay = |pieces: Range<usize>| {
        let stay = pieces.map(|piece| {
            let piece = piece..piece + 1;
            Run {
                from: From::Mine,
                mine: mine.pieces_for(&piece),
                theirs: theirs.pieces_for(&piece),
                base: piece,
            }
        });
        stay.collect::<Vec<_>>()
    };
    let met = met(&mine, &theirs);
    let whole = match (met.first(), met.last()) {
        (Some(first), Some(last)) => {
            // With what came at either end.
            let of = |side: &Side<'_>| {
                let (first, last) = (
                    side.pieces_for(&first.pieces),
                    side.pieces_for(&last.pieces),
                );
                side.read.span(&(first.start..last.end))
            };
            Conflict {
                base: was.span(&(first.pieces.start..last.pieces.end)),
                current: of(&mine),
                other: of(&theirs),
            }
        }
        (Some(_) | None, _) => conflict(&(0..0)),
    };
    for both in met {
        runs.extend(stay(next..both.pieces.start));
        next = both.pieces.end;
        let run = Run {
            from: if both.is_mine {
                From::Mine
            } else {
                From::Theirs
            },
            mine: mine.pieces_for(&both.pieces),
            theirs: theirs.pieces_for(&both.pieces),
            base: both.pieces,
        };
        if run.base.is_empty() {
            let above = run.base.start.checked_sub(1);
            let above = above.and_then(|above| was.all.get(above));
            runs.extend(together(
                above.map(|piece| piece.kind),
                (&mine.read, run.mine),
                (&theirs.read, run.theirs),
            ));
            continue;
        }
        let is_same = || mine.read.say(&run.mine).eq(theirs.read.say(&run.theirs));
        if both.is_mine && both.is_theirs && !is_same() {
            conflicts.push(conflict(&run.base));
        }
        runs.push(run);
    }
    runs.extend(stay(next..was.all.len()));
    runs.retain(|run| !run.own().is_empty());

    let texts = Texts {
        base: &was,
        mine: &mine.read,
        theirs: &theirs.read,
    };
    // Where only one side changed something, all is as that side has it.
    let is_sure = [&mine.read, &theirs.read]
        .iter()
        .any(|read| read.lines == was.lines);
    Body {
        changes: texts.written(&runs, current),
        conflicts,
        whole,
        unsure: (!is_sure).then(|| texts.expected(&runs)),
    }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum From {
    Mine,
    Theirs,
}

/// Pieces of the text that comes of the merge, and those that stand for them in each of the three texts.
#[derive(Debug, Clone)]
struct Run {
    from: From,
    base: Range<usize>,
    mine: Range<usize>,
    theirs: Range<usize>,
}

impl Run {
    fn only(from: From, pieces: Range<usize>) -> Self {
        let (mine, theirs) = match from {
            From::Mine => (pieces, 0..0),
            From::Theirs => (0..0, pieces),
        };
        Self {
            from,
            base: 0..0,
            mine,
            theirs,
        }
    }

    /// The pieces themselves, by their numbers in the text that they are taken from.
    fn own(&self) -> &Range<usize> {
        match self.from {
            From::Mine => &self.mine,
            From::Theirs => &self.theirs,
        }
    }
}

/// What both sides put below the piece `above` into one place. What is the same stands there once, up to where
/// each goes on in words of its own: from there on it is all of the current text and then all of the other one.
fn together(
    above: Option<Kind>,
    (mine, this): (&Pieces<'_>, Range<usize>),
    (theirs, that): (&Pieces<'_>, Range<usize>),
) -> Vec<Run> {
    let own = |at: Range<usize>| this.start + at.start..this.start + at.end;
    let new = |at: Range<usize>| that.start + at.start..that.start + at.end;
    let mut runs = Vec::new();
    let mut at = (0, 0);
    for hunk in apart((mine, &this), (theirs, &that)) {
        let same = own(at.0..hunk.old.start).zip(new(at.1..hunk.new.start));
        runs.extend(same.map(|(mine, theirs)| Run {
            from: From::Mine,
            base: 0..0,
            mine: mine..mine + 1,
            theirs: theirs..theirs + 1,
        }));
        let above = match hunk.old.start.checked_sub(1) {
            Some(last) => mine.all.get(this.start + last).map(|piece| piece.kind),
            None => above,
        };
        at = (hunk.old.end, hunk.new.end);
        let (of_mine, own) = by_place(above, mine, own(hunk.old));
        let (of_theirs, new) = by_place(above, theirs, new(hunk.new));
        runs.extend(
            of_mine
                .into_iter()
                .zip(of_theirs)
                .flat_map(|(own, new)| [Run::only(From::Mine, own), Run::only(From::Theirs, new)]),
        );
        runs.extend(by_level(sections(mine, own), sections(theirs, new)));
    }
    runs
}

/// What is not the same in what both sides put into one place, by numbers from its begin on. The last one is
/// the end.
fn apart(
    (mine, this): (&Pieces<'_>, &Range<usize>),
    (theirs, that): (&Pieces<'_>, &Range<usize>),
) -> Vec<Hunk> {
    let (said, that_said): (Vec<_>, Vec<_>) =
        (mine.say(this).collect(), theirs.say(that).collect());
    let kinds = |read: &Pieces<'_>, from: &Range<usize>, at: &Range<usize>| -> Vec<Kind> {
        let pieces = read.all.get(from.start + at.start..from.start + at.end);
        let pieces = pieces.unwrap_or_default().iter();
        pieces.map(|piece| piece.kind).collect()
    };
    let mut apart: Vec<Hunk> = Vec::new();
    for hunk in hunks(&said, &that_said) {
        let mut only = kinds(mine, this, &hunk.old);
        only.extend(kinds(theirs, that, &hunk.new));
        // The same line can be a name in one text and a paragraph in the other.
        let next = |at: usize, count: usize| at..(at + 1).min(count);
        let mut below = kinds(mine, this, &next(hunk.old.end, said.len()));
        below.extend(kinds(theirs, that, &next(hunk.new.end, that_said.len())));
        let is_twofold = !hunk.old.is_empty() && !hunk.new.is_empty();
        if !is_twofold && !below.iter().any(|below| is_bound(&only, *below)) {
            apart.push(hunk);
            continue;
        }
        // A rule above parts the words of each side from what stands before, and is of them.
        let start = apart.last().map_or(0, |last| last.old.end);
        let is_rule = |kind: &Kind| *kind == Kind::Rule;
        let (old, new) = if kinds(mine, this, &(start..hunk.old.start))
            .iter()
            .all(is_rule)
        {
            apart
                .pop()
                .map_or((0, 0), |last| (last.old.start, last.new.start))
        } else {
            (hunk.old.start, hunk.new.start)
        };
        apart.push(Hunk {
            old: old..said.len(),
            new: new..that_said.len(),
        });
        return apart;
    }
    apart.push(Hunk {
        old: said.len()..said.len(),
        new: that_said.len()..that_said.len(),
    });
    apart
}

/// Whether the piece `below`, which both sides have, means something else behind what `only` one of them has:
/// a name is that of the block above it, and a text belongs to its heading.
fn is_bound(only: &[Kind], below: Kind) -> bool {
    let levels = only.iter().filter_map(|kind| match kind {
        Kind::Heading(level) => Some(*level),
        Kind::Paragraph(_) | Kind::Mark | Kind::Rule | Kind::Label | Kind::Definition => None,
    });
    let highest = levels.min();
    match below {
        Kind::Label => true,
        Kind::Heading(level) => highest.is_some_and(|highest| highest < level),
        Kind::Paragraph(_) | Kind::Mark | Kind::Rule | Kind::Definition => highest.is_some(),
    }
}

/// `pieces` as what goes on the list `above` them, the names of the block above and what stands under the same
/// heading as that block; and all from the next heading on.
fn by_place(
    above: Option<Kind>,
    read: &Pieces<'_>,
    pieces: Range<usize>,
) -> ([Range<usize>; 3], Range<usize>) {
    let kinds = read.all.get(pieces.clone()).unwrap_or_default();
    let count = |from: usize, is_so: &dyn Fn(Kind) -> bool| {
        let kinds = kinds.iter().skip(from);
        from + kinds.take_while(|piece| is_so(piece.kind)).count()
    };
    let items = count(0, &|kind| above == Some(ITEM) && kind == ITEM);
    let named = count(items, &|kind| kind == Kind::Label);
    let headed = count(named, &|kind| !matches!(kind, Kind::Heading(_)));
    let [items, named, headed] = [items, named, headed].map(|at| pieces.start + at);
    (
        [pieces.start..items, items..named, named..headed],
        headed..pieces.end,
    )
}

/// `pieces`, the first of which is a heading, as headings with all that stands under each; none is deeper than
/// the one before it.
fn sections(read: &Pieces<'_>, pieces: Range<usize>) -> Vec<(u8, Range<usize>)> {
    let mut sections: Vec<(u8, Range<usize>)> = Vec::new();
    for at in pieces {
        let level = match read.all.get(at).map(|piece| piece.kind) {
            Some(Kind::Heading(level)) => Some(level),
            Some(Kind::Paragraph(_) | Kind::Mark | Kind::Rule | Kind::Label | Kind::Definition)
            | None => None,
        };
        match sections.last_mut() {
            Some((above, section)) if level.is_none_or(|level| level > *above) => {
                section.end = at + 1;
            }
            Some(_) | None => sections.push((level.unwrap_or_default(), at..at + 1)),
        }
    }
    sections
}

/// The sections of both sides, the deeper ones first: behind a higher heading of the other side they would be
/// of that one.
fn by_level(mine: Vec<(u8, Range<usize>)>, theirs: Vec<(u8, Range<usize>)>) -> Vec<Run> {
    let mut runs = Vec::with_capacity(mine.len() + theirs.len());
    let mut theirs = theirs.into_iter().peekable();
    for (level, own) in mine {
        while let Some((_, new)) = theirs.next_if(|(other, _)| *other > level) {
            runs.push(Run::only(From::Theirs, new));
        }
        runs.push(Run::only(From::Mine, own));
    }
    runs.extend(theirs.map(|(_, new)| Run::only(From::Theirs, new)));
    runs
}

/// The three texts of a merge.
struct Texts<'m, 't> {
    base: &'m Pieces<'t>,
    mine: &'m Pieces<'t>,
    theirs: &'m Pieces<'t>,
}

/// Two runs that come to stand one below the other; none is the begin or the end of the text.
#[derive(Clone, Copy)]
struct Seam<'r> {
    above: Option<&'r Run>,
    below: Option<&'r Run>,
}

impl Seam<'_> {
    /// The number of the piece below the seam in one of the texts, if the two stand there one below the other.
    fn in_text(&self, read: &Pieces<'_>, of: impl Fn(&Run) -> &Range<usize>) -> Option<usize> {
        let end = self.above.map_or(Some(0), |run| {
            let pieces = of(run);
            (!pieces.is_empty()).then_some(pieces.end)
        });
        let start = self.below.map_or(Some(read.all.len()), |run| {
            let pieces = of(run);
            (!pieces.is_empty()).then_some(pieces.start)
        });
        end.filter(|_| end == start)
    }
}

impl<'m, 't> Texts<'m, 't> {
    fn of(&self, from: From) -> &'m Pieces<'t> {
        match from {
            From::Mine => self.mine,
            From::Theirs => self.theirs,
        }
    }

    /// The pieces that the text of `runs` consists of, up to a block that somebody began and did not end: it
    /// takes in what is still told apart here.
    fn expected(&self, runs: &[Run]) -> Expected<'t> {
        let all = runs
            .iter()
            .flat_map(|run| run.own().clone().map(move |piece| (run, piece)));
        let is_open = |(run, piece): &(&Run, usize)| {
            let open = self.of(run.from).open_from;
            open.is_some_and(|open| open <= *piece)
        };
        let count = all.clone().count();
        let pieces: Vec<_> = all
            .take_while(|one| !is_open(one))
            .map(|(run, piece)| {
                let read = self.of(run.from);
                let number = piece - run.own().start;
                let kind = |read: &Pieces<'_>, own: &Range<usize>| {
                    let is_whole = own.len() == run.own().len();
                    let piece = read.all.get(own.start + number).filter(|_| is_whole);
                    piece.map(|piece| piece.kind)
                };
                let kinds = [kind(self.mine, &run.mine), kind(self.theirs, &run.theirs)];
                ExpectedPiece {
                    lines: read.lines_of(piece).to_vec(),
                    kinds: kinds.into_iter().flatten().collect(),
                }
            })
            .collect();
        Expected {
            are_all: pieces.len() == count,
            pieces,
        }
    }

    /// What makes `runs` of the current text.
    fn written(&self, runs: &[Run], current: &Text<'_>) -> Vec<Replacement> {
        let mut changes = Vec::new();
        let mut line = 0;
        let mut new: Vec<&str> = Vec::new();
        let mut above = None;
        for below in runs.iter().map(Some).chain([None]) {
            new.extend(self.between(Seam { above, below }));
            above = below;
            let Some(run) = below else {
                break;
            };
            let read = self.of(run.from);
            let lines = read.start(run.own().start)..read.end_before(run.own().end);
            match run.from {
                From::Mine => {
                    changes.extend(self.replaced(line..lines.start, &new, current));
                    new.clear();
                    line = lines.end;
                }
                From::Theirs => new.extend(read.lines.get(lines).unwrap_or_default()),
            }
        }
        changes.extend(self.replaced(line..self.mine.lines.len(), &new, current));
        changes
    }

    /// The empty lines between two runs: as the text has them in which the two stand so, the one that changed
    /// them before the one that did not.
    fn between(&self, seam: Seam<'_>) -> Vec<&'t str> {
        let of_base = seam.in_text(self.base, |run| &run.base);
        let of_mine = seam.in_text(self.mine, |run| &run.mine);
        let of_theirs = seam.in_text(self.theirs, |run| &run.theirs);
        let changed = |was: Option<&[&'t str]>, this: &'m [&'t str], that: &'m [&'t str]| {
            if was == Some(this) { that } else { this }
        };
        let gap = match (of_mine, of_theirs) {
            (Some(this), Some(that)) => changed(
                of_base.map(|was| self.base.gap(was)),
                self.mine.gap(this),
                self.theirs.gap(that),
            ),
            (Some(this), None) => self.mine.gap(this),
            (None, Some(that)) => self.theirs.gap(that),
            (None, None) => match (seam.above, seam.below) {
                (Some(_), Some(below)) => self.of(below.from).gap(below.own().start),
                (None, _) => changed(Some(self.base.gap(0)), self.mine.gap(0), self.theirs.gap(0)),
                (Some(_), None) => {
                    let end = |read: &'m Pieces<'t>| read.gap(read.all.len());
                    changed(Some(end(self.base)), end(self.mine), end(self.theirs))
                }
            },
        };
        if gap.is_empty() && self.is_joined(seam, of_mine, of_theirs) {
            return vec![""];
        }
        gap.to_vec()
    }

    /// Whether the two would become one without an empty line, and in neither text stand so without it.
    fn is_joined(&self, seam: Seam<'_>, mine: Option<usize>, theirs: Option<usize>) -> bool {
        let (Some(above), Some(below)) = (seam.above, seam.below) else {
            return false;
        };
        let last = above.own().end - 1;
        let (last, first) = (
            self.of(above.from).all.get(last),
            self.of(below.from).all.get(below.own().start),
        );
        let (Some(last), Some(first)) = (last, first) else {
            return false;
        };
        let stands = |read: &Pieces<'_>, at: Option<usize>| {
            at.is_some_and(|at| {
                let both = at.saturating_sub(1)..at + 1;
                let is_so = read.say(&both).eq([last.number, first.number]);
                is_so && read.gap(at).is_empty()
            })
        };
        grow_together(last.kind, first.kind)
            && !stands(self.mine, mine)
            && !stands(self.theirs, theirs)
    }

    /// What puts the lines `new` in place of `lines` of the current text. Lines that are the same at either end
    /// stay.
    fn replaced(
        &self,
        lines: Range<usize>,
        new: &[&str],
        current: &Text<'_>,
    ) -> Option<Replacement> {
        let old = self.mine.lines.get(lines.clone()).unwrap_or_default();
        let head = old.iter().zip(new).take_while(|(old, new)| old == new);
        let head = head.count();
        let (old, new) = (old.get(head..)?, new.get(head..)?);
        let tail = old.iter().rev().zip(new.iter().rev());
        let tail = tail.take_while(|(old, new)| old == new).count();
        let new = new.get(..new.len() - tail)?;
        let at = lines.start + head..lines.end - tail;
        if at.is_empty() && new.is_empty() {
            return None;
        }
        let end = current.line_end();
        let mut text: String = new.iter().flat_map(|line| [bare(line), end]).collect();
        let is_open = !current.text.is_empty() && !current.text.ends_with('\n');
        if is_open && at.end == self.mine.lines.len() && !text.is_empty() {
            text.truncate(text.len() - end.len());
            if at.is_empty() {
                text.insert_str(0, end);
            }
        }
        Some(Replacement {
            at: self.mine.span_of_lines(&at),
            text,
        })
    }
}

/// Whether a piece takes the lines right below it for its own, or those the ones above them.
fn grow_together(above: Kind, below: Kind) -> bool {
    match above {
        Kind::Heading(_) | Kind::Mark | Kind::Rule => false,
        Kind::Definition => matches!(below, Kind::Paragraph(_) | Kind::Label),
        Kind::Label => true,
        Kind::Paragraph(_) => above != ITEM || below != ITEM,
    }
}
