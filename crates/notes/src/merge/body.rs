//! The text behind the metadata of two changes, piece by piece.

use std::ops::Range;

use super::pieces::{Kind, Numbering, Pieces, Side, sides};
use super::{Conflict, Merged, Text, bare};
use crate::change::Replacement;
use crate::lines::{Hunk, hunks};
use crate::paragraph::ParagraphKind;

pub(super) fn merge(base: &Text<'_>, current: &Text<'_>, other: &Text<'_>, merged: &mut Merged) {
    let mut numbers = Numbering::default();
    let was = Pieces::of(base, &mut numbers);
    let read = [current, other].map(|text| Pieces::of(text, &mut numbers));
    let [mine, theirs] = sides(&was, read, &mut numbers);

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
    for both in met(&mine, &theirs) {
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
            runs.extend(together((&mine.read, run.mine), (&theirs.read, run.theirs)));
            continue;
        }
        let is_same = || mine.read.say(&run.mine).eq(theirs.read.say(&run.theirs));
        if both.is_mine && both.is_theirs && !is_same() {
            merged.conflicts.push(Conflict {
                base: was.span(&run.base),
                current: mine.read.span(&run.mine),
                other: theirs.read.span(&run.theirs),
            });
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
    merged.changes.extend(texts.written(&runs, current));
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

/// What both sides put into one place: once what is the same, and of the rest the current text first.
fn together(
    (mine, this): (&Pieces<'_>, Range<usize>),
    (theirs, that): (&Pieces<'_>, Range<usize>),
) -> Vec<Run> {
    let (said, that_said): (Vec<_>, Vec<_>) =
        (mine.say(&this).collect(), theirs.say(&that).collect());
    let is_rules = |pieces: Range<usize>| {
        let pieces = mine
            .all
            .get(this.start + pieces.start..this.start + pieces.end);
        pieces
            .unwrap_or_default()
            .iter()
            .all(|piece| piece.kind == Kind::Rule)
    };
    let is_twofold = |hunk: &Hunk| !hunk.old.is_empty() && !hunk.new.is_empty();
    // A rule that both have beside words of their own parts the words of each.
    let mut apart: Vec<Hunk> = Vec::new();
    for mut hunk in hunks(&said, &that_said) {
        let above = apart.last().map_or(0, |last| last.old.end);
        let is_apart = apart.last().is_some_and(is_twofold) || is_twofold(&hunk);
        if is_apart && is_rules(above..hunk.old.start) {
            hunk = match apart.pop() {
                Some(last) => Hunk {
                    old: last.old.start..hunk.old.end,
                    new: last.new.start..hunk.new.end,
                },
                None => Hunk {
                    old: 0..hunk.old.end,
                    new: 0..hunk.new.end,
                },
            };
        }
        apart.push(hunk);
    }
    if let Some(last) = apart.last_mut().filter(|last| is_twofold(last))
        && is_rules(last.old.end..said.len())
    {
        last.old.end = said.len();
        last.new.end = that_said.len();
    }

    let mut runs = Vec::new();
    let mut at = (this.start, that.start);
    let end = Hunk {
        old: said.len()..said.len(),
        new: that_said.len()..that_said.len(),
    };
    for hunk in apart.into_iter().chain([end]) {
        let own = this.start + hunk.old.start..this.start + hunk.old.end;
        let new = that.start + hunk.new.start..that.start + hunk.new.end;
        let same = (at.0..own.start).zip(at.1..new.start);
        runs.extend(same.map(|(mine, theirs)| Run {
            from: From::Mine,
            base: 0..0,
            mine: mine..mine + 1,
            theirs: theirs..theirs + 1,
        }));
        at = (own.end, new.end);
        let each = by_place(mine, own).into_iter().zip(by_place(theirs, new));
        runs.extend(
            each.flat_map(|(own, new)| [Run::only(From::Mine, own), Run::only(From::Theirs, new)]),
        );
    }
    runs
}

/// `pieces` as the names of the block above them, what stands under the same heading as that block, and all
/// from the next heading on.
fn by_place(read: &Pieces<'_>, pieces: Range<usize>) -> [Range<usize>; 3] {
    let kinds = read.all.get(pieces.clone()).unwrap_or_default();
    let named = kinds
        .iter()
        .take_while(|piece| piece.kind == Kind::Label)
        .count();
    let headed = kinds
        .iter()
        .position(|piece| matches!(piece.kind, Kind::Heading(_)))
        .unwrap_or(kinds.len());
    let (named, headed) = (pieces.start + named, pieces.start + headed);
    [pieces.start..named, named..headed, headed..pieces.end]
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
    const ITEM: Kind = Kind::Paragraph(ParagraphKind::Item);
    match above {
        Kind::Heading(_) | Kind::Mark | Kind::Rule => false,
        Kind::Definition => matches!(below, Kind::Paragraph(_) | Kind::Label),
        Kind::Label => true,
        Kind::Paragraph(_) => above != ITEM || below != ITEM,
    }
}
