//! A document as its pieces.

use std::collections::HashMap;

use crate::fault::{Fault, FaultKind};
use crate::front::{Front, front_of};
use crate::link::{Link, Retargeted, links_of, retargeted};
use crate::mention::Mention;
use crate::paragraph::{Paragraph, ParagraphKind, fingerprint, number};
use crate::place::Span;
use crate::region::{Marks, Region, Regions};
use crate::walk::{BlockKind, Label, trimmed, walked};

/// What a document consists of. It is of the text that it was read from, and of no other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// The whole text in whole lines, piece by piece.
    pub parts: Vec<Part>,
    pub front: Option<Front>,
    pub sections: Vec<Section>,
    pub paragraphs: Vec<Paragraph>,
    pub labels: Vec<Label>,
    pub links: Vec<Link>,
    pub mentions: Vec<Mention>,
    pub regions: Vec<Region>,
    pub faults: Vec<Fault>,
}

/// A piece of a text: whole lines, with their ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub kind: PartKind,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    Front,
    /// The heading of the section with this number.
    Heading(usize),
    /// The paragraph with this number.
    Paragraph(usize),
    /// The begin or the end of a generated region.
    Mark,
    /// Empty lines, rules, definitions of links, labels.
    Rest,
}

/// A heading and all that stands under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// The words of the heading.
    pub title: String,
    pub level: u8,
    /// The section it stands in, by its number.
    pub inside: Option<usize>,
    pub heading: Span,
    /// With the sections inside it.
    pub span: Span,
}

impl Note {
    /// Reads `text`, in which `marks` begin and end the generated regions.
    pub fn read(text: &str, marks: &Marks<'_>) -> Self {
        let (front, from, fault) = front_of(text);
        let mut walked = walked(text, from);
        let mut parts = Parts::new(text);
        let mut sections: Vec<Section> = Vec::new();
        let mut paragraphs = Vec::new();
        let mut regions = Regions::default();
        if let Some(front) = &front {
            parts.push(PartKind::Front, front.span);
        }
        let mut titles = std::mem::take(&mut walked.titles).into_iter();
        for block in &walked.blocks {
            let span = trimmed(text, block.span);
            let (kind, level) = match block.kind {
                BlockKind::Heading(level) => (None, level),
                BlockKind::Text
                | BlockKind::Item
                | BlockKind::Table
                | BlockKind::Code
                | BlockKind::Quote
                | BlockKind::Footnote
                | BlockKind::Html => (ParagraphKind::of(block.kind), 0),
            };
            let Some(kind) = kind else {
                let title = titles.next().unwrap_or_default().trim().to_owned();
                parts.push(PartKind::Heading(sections.len()), span);
                open_section(&mut sections, title, level, span);
                continue;
            };
            let pieces = if kind == ParagraphKind::Html {
                regions.parted(text, span, marks)
            } else {
                vec![(span, false)]
            };
            for (span, is_mark) in pieces {
                if is_mark && regions.take(text, span, marks) {
                    parts.push(PartKind::Mark, span);
                    continue;
                }
                parts.push(PartKind::Paragraph(paragraphs.len()), span);
                paragraphs.push(Paragraph {
                    kind,
                    span,
                    section: sections.len().checked_sub(1),
                    fingerprint: fingerprint(text, &walked, kind, span),
                    nth: 0,
                });
            }
        }
        for section in &mut sections {
            section.span.end = section.span.end.min(text.len());
        }
        let places = Headings::default().above(&sections);
        number(&mut paragraphs, |section| {
            section
                .and_then(|section| places.get(section))
                .map_or(0, |place| place + 1)
        });
        let mut links = front
            .as_ref()
            .map_or_else(Vec::new, |front| links_of(front, text));
        links.append(&mut walked.links);
        links.sort_by_key(|link| link.span);
        let (regions, of_regions) = regions.ended();
        Self {
            parts: parts.ended(),
            front,
            sections,
            paragraphs,
            labels: walked.labels,
            links,
            mentions: walked.mentions,
            regions,
            faults: fault.into_iter().chain(of_regions).collect(),
        }
    }

    /// The titles that lead to a section, from the outermost one.
    pub fn path(&self, section: Option<usize>) -> Vec<&str> {
        let mut path = Vec::new();
        let mut next = section;
        while let Some(section) = next.and_then(|at| self.sections.get(at)) {
            path.push(section.title.as_str());
            next = section.inside;
        }
        path.reverse();
        path
    }

    /// Whether a link that names these headings, or else the label, leads to a place in the document. Only letters
    /// and numbers are compared: some links leave other signs out, or write them as `-`.
    pub fn has_place(&self, headings: &[String], label: Option<&str>) -> bool {
        if let Some(label) = label {
            return self
                .labels
                .iter()
                .any(|own| own.name.eq_ignore_ascii_case(label));
        }
        let Some((last, above)) = headings.split_last() else {
            return true;
        };
        (0..self.sections.len()).any(|section| {
            let path = self.path(Some(section));
            let Some((title, outer)) = path.split_last() else {
                return false;
            };
            let mut outer = outer.iter();
            says_heading(title, last)
                && above
                    .iter()
                    .all(|heading| outer.any(|title| says_heading(title, heading)))
        })
    }

    /// What makes the links of `text`, which the document was read from, lead where `to` says; those of which
    /// it says nothing stay.
    pub fn retargeted(&self, text: &str, to: impl FnMut(&Link) -> Option<String>) -> Retargeted {
        retargeted(text, self.front.as_ref(), &self.links, to)
    }

    /// What is wrong with the generated regions, the first of it.
    pub(crate) fn region_fault(&self) -> Option<&FaultKind> {
        self.faults
            .iter()
            .map(|fault| &fault.why)
            .find(|why| why.is_of_regions())
    }
}

/// Adds a section, and ends those that do not hold it.
fn open_section(sections: &mut Vec<Section>, title: String, level: u8, heading: Span) {
    let mut inside = sections.len().checked_sub(1);
    while let Some(section) = inside.and_then(|at| sections.get_mut(at)) {
        if section.level < level {
            break;
        }
        section.span.end = heading.start;
        inside = section.inside;
    }
    sections.push(Section {
        title,
        level,
        inside,
        heading,
        span: Span::new(heading.start, usize::MAX),
    });
}

/// Numbers for the titles that lead to a section: sections with the same ones have the same number.
#[derive(Default)]
pub(crate) struct Headings<'n>(HashMap<(Option<usize>, &'n str), usize>);

impl<'n> Headings<'n> {
    /// The number of each of the `sections` of one text.
    pub(crate) fn above(&mut self, sections: &'n [Section]) -> Vec<usize> {
        let mut places: Vec<usize> = Vec::with_capacity(sections.len());
        for section in sections {
            let inside = section.inside.and_then(|at| places.get(at).copied());
            let next = self.0.len();
            let place = self.0.entry((inside, section.title.as_str()));
            places.push(*place.or_insert(next));
        }
        places
    }
}

/// The pieces of a text as they come, with what lies between them.
struct Parts<'t> {
    text: &'t str,
    all: Vec<Part>,
    end: usize,
}

impl<'t> Parts<'t> {
    const fn new(text: &'t str) -> Self {
        Self {
            text,
            all: Vec::new(),
            end: 0,
        }
    }

    /// Adds the lines on which `span` stands.
    fn push(&mut self, kind: PartKind, span: Span) {
        if span.end <= self.end {
            return;
        }
        let before = self.text.get(self.end..span.start).unwrap_or_default();
        let start = before
            .rfind('\n')
            .map_or(self.end, |end| self.end + end + 1);
        let behind = self.text.get(span.end..).unwrap_or_default();
        let end = if Span::new(start, span.end).of(self.text).ends_with('\n') {
            span.end
        } else {
            behind
                .find('\n')
                .map_or(self.text.len(), |end| span.end + end + 1)
        };
        if end <= self.end {
            return;
        }
        self.rest(start);
        self.all.push(Part {
            kind,
            span: Span::new(self.end, end),
        });
        self.end = end;
    }

    fn rest(&mut self, end: usize) {
        if self.end < end {
            self.all.push(Part {
                kind: PartKind::Rest,
                span: Span::new(self.end, end),
            });
            self.end = end;
        }
    }

    fn ended(mut self) -> Vec<Part> {
        self.rest(self.text.len());
        self.all
    }
}

/// Whether `heading` in a link names the heading `title`. A number at its end can say which of several alike it is.
fn says_heading(title: &str, heading: &str) -> bool {
    let plain = |words: &str| -> String {
        let signs = words.chars().filter(|sign| sign.is_alphanumeric());
        signs.flat_map(char::to_lowercase).collect()
    };
    let title = plain(title);
    title == plain(heading)
        || heading.rsplit_once('-').is_some_and(|(words, number)| {
            number.bytes().all(|sign| sign.is_ascii_digit()) && title == plain(words)
        })
}

#[cfg(test)]
#[path = "note_tests.rs"]
mod tests;
