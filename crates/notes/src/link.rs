//! What a document links to, and how such a link is made to lead somewhere else.

use std::borrow::Cow;

use pulldown_cmark::LinkType;
use thiserror::Error;

use crate::change::Replacement;
use crate::front::{Front, Quote};
use crate::place::Span;

/// A link to another document, to a file, or to a place in this document. What leads out of them, by an
/// address with a scheme, is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub kind: LinkKind,
    /// Whether it shows what it leads to in its place.
    pub is_embed: bool,
    pub is_struck: bool,
    pub span: Span,
    /// What it leads to, as a name or a path; empty for a place in this document.
    pub target: String,
    /// The headings that lead to the place, from the outer one.
    pub headings: Vec<String>,
    /// The label of the place.
    pub label: Option<String>,
    /// What it says in place of the target.
    pub shown: Option<Span>,
    /// Where the target is written. Links by one definition have it in common.
    pub target_span: Span,
    written: Written,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// `[[Target]]` in the text.
    Wiki,
    /// `[[Target]]` in the metadata.
    Property,
    /// `[shown](target)`, or one whose target a definition says.
    Markdown,
}

/// The signs that a target is written with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Written {
    Plain,
    In(Quote),
    Percent,
    Angled,
}

/// A target that no `[[link]]` can name.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("no link [[…]] can name '{0}'")]
pub struct Unlinkable(pub String);

impl Link {
    /// The target `to` in the signs of this link.
    fn write(&self, to: &str) -> Result<String, Unlinkable> {
        let is_apart =
            |sign: char| matches!(sign, '[' | ']' | '|' | '#' | '^') || sign.is_control();
        match self.written {
            Written::Plain | Written::In(_) if to.contains(is_apart) => {
                Err(Unlinkable(to.to_owned()))
            }
            Written::Plain => Ok(to.to_owned()),
            Written::In(Quote::Single) => Ok(to.replace('\'', "''")),
            Written::In(Quote::Double) => Ok(to.replace('\\', "\\\\").replace('"', "\\\"")),
            Written::Percent => Ok(percent_encoded(to, |sign| {
                sign.is_whitespace() || matches!(sign, '(' | ')' | '<' | '>' | '\\' | '"')
            })),
            Written::Angled => Ok(percent_encoded(to, |sign| matches!(sign, '<' | '>' | '\\'))),
        }
    }
}

/// What makes the links of a document lead where `to` says; those of which it says nothing stay.
///
/// # Errors
/// A new target that a link cannot name in the signs it is written with.
pub(crate) fn retargeted(
    links: &[Link],
    mut to: impl FnMut(&Link) -> Option<String>,
) -> Result<Vec<Replacement>, Unlinkable> {
    let mut changes = Vec::new();
    for link in links {
        if let Some(new) = to(link) {
            changes.push(Replacement {
                at: link.target_span,
                text: link.write(&new)?,
            });
        }
    }
    changes.sort_by_key(|change| change.at);
    changes.dedup_by_key(|change| change.at);
    Ok(changes)
}

/// A link whose end is not read yet.
#[derive(Debug)]
pub(crate) struct OpenLink {
    span: Span,
    kind: LinkType,
    is_embed: bool,
    /// What the parser made of the target.
    target: String,
    /// The label of its definition.
    label: String,
    /// The end of what it holds.
    holds: usize,
}

impl OpenLink {
    pub(crate) fn new(
        span: Span,
        kind: LinkType,
        is_embed: bool,
        target: &str,
        label: &str,
    ) -> Self {
        Self {
            span,
            kind,
            is_embed,
            target: target.to_owned(),
            label: label.to_owned(),
            holds: span.start + 1 + usize::from(is_embed),
        }
    }

    pub(crate) const fn is_wiki(&self) -> bool {
        matches!(self.kind, LinkType::WikiLink { .. })
    }

    pub(crate) fn holds_up_to(&mut self, end: usize) {
        self.holds = self.holds.max(end);
    }

    /// The link once its end is read; `definition` says where the definition of a label stands.
    pub(crate) fn closed(
        self,
        text: &str,
        is_struck: bool,
        definition: impl Fn(&str) -> Option<Span>,
    ) -> Option<Link> {
        let target = match self.kind {
            LinkType::WikiLink { .. } => {
                return wiki(text, self.span, self.is_embed, is_struck);
            }
            LinkType::Autolink | LinkType::Email => return None,
            LinkType::ReferenceUnknown | LinkType::CollapsedUnknown | LinkType::ShortcutUnknown => {
                return None;
            }
            LinkType::Inline => {
                let behind = Span::new(self.holds, self.span.end);
                let start = behind.start + behind.of(text).find("](")? + 2;
                written_target(text, Span::new(start, self.span.end))
            }
            LinkType::Reference | LinkType::Collapsed | LinkType::Shortcut => {
                let place = definition(&self.label)?;
                let start = place.start + place.of(text).find("]:")? + 2;
                written_target(text, Span::new(start, place.end))
            }
        };
        if leads_out(&self.target) {
            return None;
        }
        let shown = Span::new(self.span.start + 1 + usize::from(self.is_embed), self.holds);
        let (whole, written) = target;
        let name = whole.of(text).split('#').next().unwrap_or_default();
        let (path, place) = self.target.split_once('#').unwrap_or((&self.target, ""));
        let (headings, label) = place_of(&percent_decoded(place));
        Some(Link {
            kind: LinkKind::Markdown,
            is_embed: self.is_embed,
            is_struck,
            span: self.span,
            target: percent_decoded(path).into_owned(),
            headings,
            label,
            shown: (!shown.is_empty()).then_some(shown),
            target_span: Span::new(whole.start, whole.start + name.len()),
            written,
        })
    }
}

/// The links `[[…]]` in the metadata.
pub(crate) fn links_of(front: &Front, text: &str) -> Vec<Link> {
    let mut links = Vec::new();
    let mut at = front.inside.start;
    for line in front.inside.of(text).split_inclusive('\n') {
        let mut rest = line;
        let mut from = at;
        while let Some(start) = rest.find("[[") {
            let start = start
                + rest
                    .get(start..)
                    .map_or(0, |run| run.len() - run.trim_start_matches('[').len());
            let inside = rest.get(start..).unwrap_or_default();
            let end = inside.find(['[', ']']).unwrap_or(inside.len());
            let behind = inside.get(end..).unwrap_or_default();
            if behind.starts_with("]]") {
                let span = Span::new(from + start - 2, from + start + end + 2);
                links.extend(property(front, text, span));
            }
            from += start + end;
            rest = behind;
        }
        at += line.len();
    }
    links
}

fn property(front: &Front, text: &str, span: Span) -> Option<Link> {
    let quoted = front
        .quoted
        .partition_point(|quoted| quoted.span.start <= span.start);
    let quoted = quoted
        .checked_sub(1)
        .and_then(|last| front.quoted.get(last))
        .filter(|quoted| quoted.span.holds(span));
    let link = wiki(text, span, false, false)?;
    let by = quoted.map(|quoted| quoted.by);
    let unquoted = |words: String| match by {
        None => words,
        Some(Quote::Single) => words.replace("''", "'"),
        Some(Quote::Double) => words.replace("\\\"", "\"").replace("\\\\", "\\"),
    };
    Some(Link {
        kind: LinkKind::Property,
        written: by.map_or(Written::Plain, Written::In),
        target: unquoted(link.target),
        headings: link.headings.into_iter().map(unquoted).collect(),
        ..link
    })
}

/// The link `[[…]]` that stands at `span`; none where a line ends in it.
fn wiki(text: &str, span: Span, is_embed: bool, is_struck: bool) -> Option<Link> {
    let inside = Span::new(span.start + 2 + usize::from(is_embed), span.end - 2);
    let words = inside.of(text);
    if words.contains('\n') {
        return None;
    }
    // A table takes the bare sign for the end of a cell.
    let (target, shown) = match words.split_once('|') {
        Some((target, shown)) => {
            let shown = Span::new(inside.end - shown.len(), inside.end);
            (target.strip_suffix('\\').unwrap_or(target), Some(shown))
        }
        None => (words, None),
    };
    let (name, place) = target.split_once('#').unwrap_or((target, ""));
    let start = inside.start + name.len() - name.trim_start().len();
    let name = name.trim();
    let (headings, label) = place_of(place);
    Some(Link {
        kind: LinkKind::Wiki,
        is_embed,
        is_struck,
        span,
        target: name.to_owned(),
        headings,
        label,
        shown: shown.filter(|shown| !shown.is_empty()),
        target_span: Span::new(start, start + name.len()),
        written: Written::Plain,
    })
}

/// The headings and the label that stand behind the `#` of a target.
fn place_of(place: &str) -> (Vec<String>, Option<String>) {
    let mut headings = Vec::new();
    let mut label = None;
    for part in place
        .split('#')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        match part.strip_prefix('^') {
            Some(name) => label = Some(name.to_owned()),
            None => headings.push(part.to_owned()),
        }
    }
    (headings, label)
}

/// Where the target stands at the head of `within`, and the signs it is written with.
fn written_target(text: &str, within: Span) -> (Span, Written) {
    let words = within.of(text);
    let start = within.start + words.len() - words.trim_start().len();
    let words = words.trim_start();
    if let Some(angled) = words.strip_prefix('<') {
        let end = unescaped(angled, |sign, _| sign == '>');
        return (Span::new(start + 1, start + 1 + end), Written::Angled);
    }
    let end = unescaped(words, |sign, open| {
        sign.is_whitespace() || (sign == ')' && open == 0)
    });
    (Span::new(start, start + end), Written::Percent)
}

/// Where the first sign stands that ends something, told how many parentheses are open before it.
fn unescaped(words: &str, ends: impl Fn(char, usize) -> bool) -> usize {
    let mut open = 0_usize;
    let mut is_escaped = false;
    for (at, sign) in words.char_indices() {
        if is_escaped {
            is_escaped = false;
            continue;
        }
        if ends(sign, open) {
            return at;
        }
        match sign {
            '\\' => is_escaped = true,
            '(' => open += 1,
            ')' => open = open.saturating_sub(1),
            _ => {}
        }
    }
    words.len()
}

/// Whether an address has a scheme or names a host.
fn leads_out(target: &str) -> bool {
    let scheme = target.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|sign: char| sign.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|sign| sign.is_ascii_alphanumeric() || matches!(sign, '+' | '.' | '-'))
    });
    scheme || target.starts_with("//")
}

fn percent_encoded(path: &str, is_encoded: impl Fn(char) -> bool) -> String {
    let mut encoded = String::with_capacity(path.len());
    for sign in path.chars() {
        if matches!(sign, '%' | '#' | '?') || sign.is_control() || is_encoded(sign) {
            for byte in sign.encode_utf8(&mut [0; 4]).bytes() {
                encoded.push_str(&format!("%{byte:02X}"));
            }
        } else {
            encoded.push(sign);
        }
    }
    encoded
}

/// `path` with its percent signs read; as it is where they say no text.
fn percent_decoded(path: &str) -> Cow<'_, str> {
    if !path.contains('%') {
        return Cow::Borrowed(path);
    }
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((&first, behind)) = rest.split_first() {
        let digit = |at: usize| char::from(*behind.get(at)?).to_digit(16);
        let code = digit(0).zip(digit(1)).map(|(high, low)| high * 16 + low);
        let read = code
            .filter(|_| first == b'%')
            .and_then(|code| u8::try_from(code).ok());
        match read {
            Some(byte) => {
                bytes.push(byte);
                rest = behind.get(2..).unwrap_or_default();
            }
            None => {
                bytes.push(first);
                rest = behind;
            }
        }
    }
    String::from_utf8(bytes).map_or(Cow::Borrowed(path), Cow::Owned)
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
