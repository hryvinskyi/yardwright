//! Generated regions: what a program writes between two marks, each a comment on a line of its own.

use std::collections::HashSet;

use thiserror::Error;

use crate::change::{Replacement, replaced};
use crate::fault::{Fault, FaultKind};
use crate::note::Note;
use crate::place::Span;
use crate::walk::trimmed;

/// The words of the comments that begin and end a generated region.
#[derive(Debug, Clone, Copy)]
pub struct Marks<'m> {
    /// Its kind follows in the comment.
    pub begins: &'m str,
    pub ends: &'m str,
}

/// What a program writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// What the mark calls it.
    pub kind: String,
    /// With both marks.
    pub span: Span,
    /// The lines between the marks.
    pub inside: Span,
}

/// Why a generated region does not get what is written for it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RegionRefused {
    #[error("no generated region is called '{0}'")]
    Missing(String),
    #[error("{0}")]
    Unsound(FaultKind),
    /// The new text begins or ends a region, or takes its end for its own.
    #[error("the new text of '{0}' does not stay between the marks")]
    Spills(String),
}

/// The regions as their marks come.
#[derive(Default)]
pub(crate) struct Regions {
    all: Vec<Region>,
    kinds: HashSet<String>,
    faults: Vec<Fault>,
    open: Option<Region>,
    /// Whether another one began in the open region.
    is_broken: bool,
}

enum Mark<'t> {
    Begins(&'t str),
    Ends,
}

impl Regions {
    /// Takes the block at `span` if it is a mark.
    pub(crate) fn take(&mut self, text: &str, span: Span, marks: &Marks<'_>) -> bool {
        let is_at_edge = span.start == 0
            || text
                .get(..span.start)
                .is_some_and(|before| before.ends_with(['\n', '\u{feff}']));
        let Some(mark) = mark_of(span.of(text), marks).filter(|_| is_at_edge) else {
            return false;
        };
        let behind = text.get(span.end..).unwrap_or_default();
        let next = behind
            .find('\n')
            .map_or(text.len(), |end| span.end + end + 1);
        match (mark, self.open.take()) {
            (Mark::Begins(kind), None) => {
                self.open = Some(Region {
                    kind: kind.to_owned(),
                    span,
                    inside: Span::empty(next),
                });
            }
            (Mark::Begins(_), Some(open)) => {
                self.fault(FaultKind::RegionNested, span);
                self.open = Some(open);
                self.is_broken = true;
            }
            (Mark::Ends, None) => self.fault(FaultKind::RegionStray, span),
            (Mark::Ends, Some(open)) => {
                if !std::mem::take(&mut self.is_broken) {
                    self.close(open, span);
                }
            }
        }
        true
    }

    fn close(&mut self, open: Region, end: Span) {
        let region = Region {
            span: Span::new(open.span.start, end.end),
            inside: Span::new(open.inside.start, end.start),
            ..open
        };
        if !self.kinds.insert(region.kind.clone()) {
            self.fault(FaultKind::RegionTwice(region.kind.clone()), region.span);
        }
        self.all.push(region);
    }

    fn fault(&mut self, why: FaultKind, at: Span) {
        self.faults.push(Fault { why, at });
    }

    pub(crate) fn ended(mut self) -> (Vec<Region>, Vec<Fault>) {
        if let Some(open) = self.open.take() {
            self.fault(FaultKind::RegionOpen, open.span);
        }
        (self.all, self.faults)
    }
}

/// The pieces of the block of HTML at `html`: each mark on its line, and what stands between them. Such a
/// block goes on up to an empty line, whatever its lines are; but what is a comment or a script to its end is
/// one piece.
pub(crate) fn by_marks(text: &str, html: Span, marks: &Marks<'_>) -> Vec<Span> {
    let words = html.of(text);
    let begin = words.trim_start().to_ascii_lowercase();
    let is_closed = ["<script", "<pre", "<style", "<textarea"]
        .iter()
        .any(|tag| {
            let behind = begin.strip_prefix(tag);
            behind.is_some_and(|behind| {
                !behind.starts_with(|sign: char| sign.is_alphanumeric() || sign == '-')
            })
        });
    if is_closed || begin.starts_with("<!") || begin.starts_with("<?") {
        return vec![html];
    }
    let mut pieces = Vec::new();
    let mut rest = Span::empty(html.start);
    for line in words.split_inclusive('\n') {
        let said = line.trim_end();
        let at = Span::new(rest.end, rest.end + said.len());
        rest.end += line.len();
        if mark_of(said, marks).is_some() {
            pieces.extend([trimmed(text, Span::new(rest.start, at.start)), at]);
            rest.start = rest.end;
        }
    }
    pieces.push(trimmed(text, rest));
    pieces.retain(|piece| !piece.is_empty());
    pieces
}

fn mark_of<'t>(block: &'t str, marks: &Marks<'_>) -> Option<Mark<'t>> {
    let words = block.strip_prefix("<!--")?.strip_suffix("-->")?.trim();
    if words.contains(['\n', '<', '>']) {
        return None;
    }
    if words == marks.ends {
        return Some(Mark::Ends);
    }
    let kind = words.strip_prefix(marks.begins)?;
    (kind.is_empty() || kind.starts_with(char::is_whitespace))
        .then(|| Mark::Begins(kind.trim_start()))
}

/// What puts `new` between the marks of the region `kind` of `text`.
///
/// # Errors
/// There is no such region, the marks of the text are not in order, or `new` would not stay between them.
pub fn regenerated(
    text: &str,
    marks: &Marks<'_>,
    kind: &str,
    new: &str,
) -> Result<Replacement, RegionRefused> {
    let note = Note::read(text, marks);
    if let Some(why) = note.region_fault() {
        return Err(RegionRefused::Unsound(why.clone()));
    }
    let named = |note: &Note| note.regions.iter().position(|region| region.kind == kind);
    let missing = || RegionRefused::Missing(kind.to_owned());
    let at = named(&note).ok_or_else(missing)?;
    let inside = note.regions.get(at).ok_or_else(missing)?.inside;
    let mut lines = new.to_owned();
    if !lines.is_empty() && !lines.ends_with('\n') {
        lines.push('\n');
    }
    let change = Replacement {
        at: inside,
        text: lines,
    };
    let next = replaced(text, std::slice::from_ref(&change));
    let read = Note::read(&next, marks);
    let kinds = |note: &Note| {
        note.regions
            .iter()
            .map(|region| region.kind.clone())
            .collect::<Vec<_>>()
    };
    let stays = read.region_fault().is_none()
        && kinds(&read) == kinds(&note)
        && read
            .regions
            .get(at)
            .is_some_and(|region| region.inside.of(&next) == change.text);
    if stays {
        Ok(change)
    } else {
        Err(RegionRefused::Spills(kind.to_owned()))
    }
}

#[cfg(test)]
#[path = "region_tests.rs"]
mod tests;
