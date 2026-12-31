//! Changes of a document by its paragraphs: one is named by what it says, and the rest stays as it is.

use std::collections::BTreeSet;

use thiserror::Error;

use crate::change::{Replacement, replaced};
use crate::note::{Note, PartKind};
use crate::paragraph::{Fingerprint, ParagraphKind};
use crate::place::Span;
use crate::region::Marks;

/// Which paragraph is meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParagraphAt {
    pub fingerprint: Fingerprint,
    /// The titles above it, all of them or the last ones, if they are said. Empty, they say that it stands above
    /// the first heading.
    pub headings: Option<Vec<String>>,
    /// Which one it is of those with this fingerprint under the same headings, the first being 0.
    pub nth: Option<usize>,
}

/// One change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Replace {
        paragraph: ParagraphAt,
        text: String,
    },
    Remove {
        paragraph: ParagraphAt,
    },
    /// Puts a text below a paragraph.
    After {
        paragraph: ParagraphAt,
        text: String,
    },
    /// Puts a text at the end of what stands right under a heading; one that begins with a heading itself, at
    /// the end of the whole section. No titles stand for what is above the first heading.
    Under {
        headings: Vec<String>,
        text: String,
    },
}

/// Why nothing is changed. Each names the change at fault by its number, the first being 0.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EditRefused {
    #[error("no paragraph of the document is the one that is named")]
    ParagraphUnknown {
        edit: usize,
        /// The paragraphs under the headings that were named, or all where no such heading was.
        paragraphs: Vec<usize>,
    },
    #[error("more than one paragraph is the one that is named")]
    ParagraphAmbiguous { edit: usize, paragraphs: Vec<usize> },
    #[error("the document has no such heading")]
    HeadingUnknown { edit: usize },
    #[error("the document has more than one such heading")]
    HeadingAmbiguous { edit: usize, sections: Vec<usize> },
    #[error("a change has no text")]
    NoText { edit: usize },
    #[error("two changes are of one paragraph")]
    Twice { edit: usize },
    /// A block of code that is not closed does this, or a line that makes a heading of the text above it.
    #[error("the new text would change what stands around it")]
    Spills,
}

/// What the `edits` come to in `text`, all of them or none. Each is of the text as it is given.
///
/// # Errors
/// [`EditRefused`] for the first that cannot be made, or when they would change more than they name.
pub fn edited(
    marks: &Marks<'_>,
    text: &str,
    edits: &[Edit],
) -> Result<Vec<Replacement>, EditRefused> {
    let desk = Desk {
        text,
        note: Note::read(text, marks),
    };
    let mut touched = BTreeSet::new();
    let mut changes = Vec::with_capacity(edits.len());
    for (edit, asked) in edits.iter().enumerate() {
        let new = |text| New::read(text, marks).ok_or(EditRefused::NoText { edit });
        let mut touch = |paragraph| {
            let is_first = touched.insert(paragraph);
            is_first.then_some(()).ok_or(EditRefused::Twice { edit })
        };
        changes.push(match asked {
            Edit::Replace { paragraph, text } => {
                let (new, number) = (new(text)?, desk.find(edit, paragraph)?);
                touch(number)?;
                let at = desk.note.paragraphs.get(number).map(|found| found.span);
                Replacement {
                    at: at.ok_or(EditRefused::Spills)?,
                    text: new.text.to_owned(),
                }
            }
            Edit::Remove { paragraph } => {
                let number = desk.find(edit, paragraph)?;
                touch(number)?;
                desk.without(number)?
            }
            Edit::After { paragraph, text } => {
                let (new, number) = (new(text)?, desk.find(edit, paragraph)?);
                desk.after(number, &new)?
            }
            Edit::Under { headings, text } => desk.under(edit, headings, &new(text)?)?,
        });
    }
    // Two texts for one place come in the order in which they were asked for.
    changes.sort_by_key(|change| (change.at.start, change.at.end));
    part(&mut changes);
    desk.stays_around(marks, &changes, &touched)?;
    Ok(changes)
}

/// What puts `edition` into `text` in place of the whole lines of a piece, as somebody who had it there would
/// have them: an empty one takes them out, and one in place of nothing is put between the lines there.
pub fn with_edition(marks: &Marks<'_>, text: &str, place: Span, edition: &str) -> Replacement {
    let desk = Desk {
        text,
        note: Note::read(text, marks),
    };
    let front = desk.note.front.as_ref();
    let is_metadata = front.is_some_and(|front| place.end < front.span.end);
    let new = New::read(edition, marks).filter(|_| !is_metadata);
    match new {
        Some(new) if place.is_empty() => {
            let is_item = new.first == Some(First::Item);
            let (at, goes_on) = match desk.items_beside(place) {
                [Some(above), Some(below)] if is_item => (above.end, above.end == below.start),
                [Some(above), None] if is_item => (above.end, true),
                [None, Some(below)] if is_item => (below.start, true),
                [_, _] => (place.start, false),
            };
            desk.put(at, &new, goes_on)
        }
        None if !is_metadata => desk.cut(place),
        Some(_) | None => {
            let is_open = !edition.is_empty() && !edition.ends_with('\n');
            let end = if is_open && place.end < text.len() {
                "\n"
            } else {
                ""
            };
            Replacement {
                at: place,
                text: format!("{edition}{end}"),
            }
        }
    }
}

/// Leaves to one change the empty lines that two would take: what is put between them needs those above it.
fn part(changes: &mut [Replacement]) {
    let mut rest = changes;
    while let [change, next @ ..] = rest {
        if let Some(next) = next.first_mut()
            && next.at.start < change.at.end
        {
            if next.at.is_empty() {
                change.at.end = next.at.start;
            } else {
                next.at.start = change.at.end;
            }
        }
        rest = next;
    }
}

/// A new text, without the empty lines around it.
struct New<'e> {
    text: &'e str,
    /// What it begins with.
    first: Option<First>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum First {
    Heading,
    Item,
}

impl<'e> New<'e> {
    /// `None` for a text that says nothing.
    fn read(text: &'e str, marks: &Marks<'_>) -> Option<Self> {
        let begins = text
            .split_inclusive('\n')
            .take_while(|line| line.trim().is_empty());
        let from = begins.map(str::len).sum::<usize>();
        let text = text.get(from..)?.trim_end();
        if text.is_empty() {
            return None;
        }
        let note = Note::read(text, marks);
        let first = note.parts.first().and_then(|part| match part.kind {
            PartKind::Heading(_) => Some(First::Heading),
            PartKind::Paragraph(number) => {
                let kind = note.paragraphs.get(number)?.kind;
                (kind == ParagraphKind::Item).then_some(First::Item)
            }
            PartKind::Front | PartKind::Mark | PartKind::Rest => None,
        });
        Some(Self { text, first })
    }
}

/// The text that is changed.
struct Desk<'t> {
    text: &'t str,
    note: Note,
}

impl Desk<'_> {
    /// The number of the paragraph that is meant.
    fn find(&self, edit: usize, at: &ParagraphAt) -> Result<usize, EditRefused> {
        let sections = at.headings.as_ref().map(|titles| self.sections(titles));
        let is_there = |number: usize| {
            let paragraph = self.note.paragraphs.get(number);
            let section = paragraph.and_then(|paragraph| paragraph.section);
            sections
                .as_ref()
                .is_none_or(|sections| sections.contains(&section))
        };
        let there: Vec<usize> = (0..self.note.paragraphs.len())
            .filter(|&number| is_there(number))
            .collect();
        let fits = |number: &usize| {
            self.note.paragraphs.get(*number).is_some_and(|paragraph| {
                paragraph.fingerprint == at.fingerprint
                    && at.nth.is_none_or(|nth| nth == paragraph.nth)
            })
        };
        let paragraphs: Vec<usize> = there.iter().copied().filter(fits).collect();
        match paragraphs.as_slice() {
            [number] => Ok(*number),
            [] => Err(EditRefused::ParagraphUnknown {
                edit,
                paragraphs: if there.is_empty() {
                    (0..self.note.paragraphs.len()).collect()
                } else {
                    there
                },
            }),
            [_, _, ..] => Err(EditRefused::ParagraphAmbiguous { edit, paragraphs }),
        }
    }

    /// The sections to which these titles lead, or whose last titles they are when none has them alone; `None`
    /// is what stands above the first heading.
    fn sections(&self, titles: &[String]) -> Vec<Option<usize>> {
        if titles.is_empty() {
            return vec![None];
        }
        let paths = (0..self.note.sections.len())
            .map(|number| (Some(number), self.note.path(Some(number))))
            .filter(|(_, path)| {
                let from = path.len().checked_sub(titles.len());
                from.and_then(|from| path.get(from..))
                    .is_some_and(|last| last == titles)
            })
            .collect::<Vec<_>>();
        let is_whole = |path: &[&str]| path.len() == titles.len();
        let has_whole = paths.iter().any(|(_, path)| is_whole(path));
        paths
            .into_iter()
            .filter(|(_, path)| !has_whole || is_whole(path))
            .map(|(number, _)| number)
            .collect()
    }

    /// The whole lines of a paragraph.
    fn lines_of(&self, number: usize) -> Result<Span, EditRefused> {
        let part = self
            .note
            .parts
            .iter()
            .find(|part| part.kind == PartKind::Paragraph(number));
        part.map(|part| part.span).ok_or(EditRefused::Spills)
    }

    fn is_item(&self, number: usize) -> bool {
        let paragraph = self.note.paragraphs.get(number);
        paragraph.is_some_and(|paragraph| paragraph.kind == ParagraphKind::Item)
    }

    /// Takes the lines of a paragraph out with the name on a line of its own that no other one has.
    fn without(&self, number: usize) -> Result<Replacement, EditRefused> {
        let mut lines = self.lines_of(number)?;
        let own = |names: Span| lines.holds(names);
        lines.end = self.below_names(lines.end, own);
        Ok(self.cut(lines))
    }

    /// Takes whole lines out, and of the empty lines around them those that nothing needs any more.
    fn cut(&self, lines: Span) -> Replacement {
        let (before, behind) = self.around(lines);
        let empty_before = before.len() - filled(before).len();
        let empty_behind = behind.len() - behind_empty(behind).len();
        let is_last = empty_behind == behind.len();
        let at = if is_last {
            Span::new(lines.start - empty_before, lines.end)
        } else if empty_before > 0 || filled(before).is_empty() {
            Span::new(lines.start, lines.end + empty_behind)
        } else {
            lines
        };
        let is_in_list = || self.items_beside(lines).iter().all(Option::is_some);
        let would_join = !is_last && empty_before == 0 && empty_behind == 0;
        let parts = would_join && !filled(before).is_empty() && !is_in_list();
        Replacement {
            at,
            text: if parts { "\n" } else { "" }.to_owned(),
        }
    }

    /// The items of lists above and below these lines, with nothing but empty lines between.
    fn items_beside(&self, lines: Span) -> [Option<Span>; 2] {
        let parts = || {
            let parts = self.note.parts.iter();
            parts.filter(|part| part.kind != PartKind::Rest)
        };
        let above = parts().take_while(|part| part.span.end <= lines.start);
        let below = parts().find(|part| part.span.start >= lines.end);
        [above.last(), below].map(|part| {
            let item = part.filter(|part| match part.kind {
                PartKind::Paragraph(number) => self.is_item(number),
                PartKind::Front | PartKind::Heading(_) | PartKind::Mark | PartKind::Rest => false,
            });
            item.map(|part| part.span)
        })
    }

    /// Puts `new` below a paragraph, and below the name that this one has on a line of its own.
    fn after(&self, number: usize, new: &New<'_>) -> Result<Replacement, EditRefused> {
        let lines = self.lines_of(number)?;
        let goes_on = self.is_item(number) && new.first == Some(First::Item);
        let paragraph = self.note.paragraphs.get(number).map(|found| found.span);
        let is_of_it = |names: Span| paragraph.is_some_and(|paragraph| names.holds(paragraph));
        let end = if goes_on {
            lines.end
        } else {
            self.below_names(lines.end, is_of_it)
        };
        Ok(self.put(end, new, goes_on))
    }

    /// The end of the last line below `end` with a name of the piece that `is_of_it` takes.
    fn below_names(&self, end: usize, is_of_it: impl Fn(Span) -> bool) -> usize {
        let labels = self.note.labels.iter();
        let below = labels.filter(|label| label.span.start >= end && is_of_it(label.names));
        let ends = below.map(|label| self.line_end(label.span.end));
        ends.max().unwrap_or(end)
    }

    fn under(
        &self,
        edit: usize,
        headings: &[String],
        new: &New<'_>,
    ) -> Result<Replacement, EditRefused> {
        let sections = self.sections(headings);
        let section = match sections.as_slice() {
            [section] => *section,
            [] => return Err(EditRefused::HeadingUnknown { edit }),
            [_, _, ..] => {
                let sections = sections.into_iter().flatten().collect();
                return Err(EditRefused::HeadingAmbiguous { edit, sections });
            }
        };
        let of = section.and_then(|number| self.note.sections.get(number));
        let is_section = new.first == Some(First::Heading);
        let mut from = 0;
        let mut end = self.text.len();
        let mut last = None;
        for part in &self.note.parts {
            match part.kind {
                PartKind::Front => from = part.span.end,
                PartKind::Heading(number) if Some(number) == section => {
                    (from, last) = (part.span.end, None);
                }
                PartKind::Heading(number) if section.is_none_or(|section| number > section) => {
                    let is_inside = || {
                        let inner = self.note.sections.get(number);
                        of.zip(inner)
                            .is_some_and(|(of, inner)| of.span.holds(inner.heading))
                    };
                    if !is_section || !is_inside() {
                        end = part.span.start;
                        break;
                    }
                    last = None;
                }
                PartKind::Paragraph(number) => last = Some(number),
                PartKind::Heading(_) | PartKind::Mark => last = None,
                PartKind::Rest => {}
            }
        }
        let inside = self.text.get(from..end).unwrap_or_default();
        let at = from + filled(inside).len();
        let is_right_below = |number| self.lines_of(number).is_ok_and(|lines| lines.end == at);
        let goes_on = new.first == Some(First::Item)
            && last.is_some_and(|number| self.is_item(number) && is_right_below(number));
        Ok(self.put(at, new, goes_on))
    }

    /// Puts `new` between two lines. An empty line parts it from what stands there, unless it goes on the list
    /// above.
    fn put(&self, at: usize, new: &New<'_>, goes_on: bool) -> Replacement {
        let (before, behind) = self.around(Span::empty(at));
        let mut text = String::with_capacity(new.text.len() + 4);
        if !before.is_empty() && !before.ends_with('\n') {
            text.push('\n');
        }
        let is_first = filled(before).is_empty();
        if !goes_on && !is_first && filled(before).len() == before.len() {
            text.push('\n');
        }
        text.push_str(new.text);
        text.push('\n');
        if !goes_on && !behind.is_empty() && behind_empty(behind).len() == behind.len() {
            text.push('\n');
        }
        let at = Span::empty(at);
        Replacement { at, text }
    }

    /// What stands before a piece, without the metadata, and what stands behind it.
    fn around(&self, piece: Span) -> (&str, &str) {
        let front = self.note.front.as_ref().map_or(0, |front| front.span.end);
        let before = self.text.get(front..piece.start).unwrap_or_default();
        (before, self.text.get(piece.end..).unwrap_or_default())
    }

    /// Where the line ends on which `at` stands.
    fn line_end(&self, at: usize) -> usize {
        let behind = self.text.get(at..).unwrap_or_default();
        behind
            .find('\n')
            .map_or(self.text.len(), |end| at + end + 1)
    }

    /// Whether everything that is not in `changes` is what it was, piece by piece.
    fn stays_around(
        &self,
        marks: &Marks<'_>,
        changes: &[Replacement],
        touched: &BTreeSet<usize>,
    ) -> Result<(), EditRefused> {
        let text = replaced(self.text, changes);
        let new = Desk {
            note: Note::read(&text, marks),
            text: &text,
        };
        let mut came = Vec::with_capacity(changes.len());
        let (mut taken, mut added) = (0, 0);
        for change in changes {
            let start = change.at.start + added - taken;
            came.push(Span::new(start, start + change.text.len()));
            added += change.text.len();
            taken += change.at.end - change.at.start;
        }
        let was = self.pieces(|part, _| match part {
            PartKind::Paragraph(number) => !touched.contains(&number),
            PartKind::Front | PartKind::Heading(_) | PartKind::Mark | PartKind::Rest => true,
        });
        let is = new.pieces(|_, span| !came.iter().any(|came| came.holds(span)));
        let is_sound = new.note.region_fault().is_none() || self.note.region_fault().is_some();
        if was == is && is_sound {
            Ok(())
        } else {
            Err(EditRefused::Spills)
        }
    }

    /// What the pieces say that `counts` takes, in their order.
    fn pieces(&self, counts: impl Fn(PartKind, Span) -> bool) -> Vec<Piece<'_>> {
        let written = |span: Span| Piece::Written(span.of(self.text).trim_end());
        let pieces = self.note.parts.iter().filter_map(|part| {
            let (piece, span) = match part.kind {
                PartKind::Front | PartKind::Mark => (written(part.span), part.span),
                PartKind::Heading(number) => {
                    let section = self.note.sections.get(number)?;
                    let piece = Piece::Heading(section.level, &section.title);
                    (piece, section.heading)
                }
                PartKind::Paragraph(number) => {
                    let paragraph = self.note.paragraphs.get(number)?;
                    let piece = Piece::Paragraph(paragraph.kind, paragraph.fingerprint);
                    (piece, paragraph.span)
                }
                PartKind::Rest => return None,
            };
            counts(part.kind, span).then_some(piece)
        });
        pieces.collect()
    }
}

/// What a piece of a text says.
#[derive(PartialEq, Eq)]
enum Piece<'t> {
    Written(&'t str),
    Heading(u8, &'t str),
    Paragraph(ParagraphKind, Fingerprint),
}

/// `text` without the empty lines at its end.
fn filled(text: &str) -> &str {
    let empty = text
        .split_inclusive('\n')
        .rev()
        .take_while(|line| line.trim().is_empty());
    let empty = empty.map(str::len).sum::<usize>();
    text.get(..text.len() - empty).unwrap_or_default()
}

/// `text` without the empty lines at its head.
fn behind_empty(text: &str) -> &str {
    let empty = text
        .split_inclusive('\n')
        .take_while(|line| line.trim().is_empty());
    let empty = empty.map(str::len).sum::<usize>();
    text.get(empty..).unwrap_or_default()
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
