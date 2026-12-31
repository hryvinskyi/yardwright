//! What a document links to, and how such a link is made to lead somewhere else.

use std::borrow::Cow;

use pulldown_cmark::{Event, LinkType, Parser};

use crate::change::{Replacement, replaced};
use crate::front::{Front, Quote, front_of};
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

/// What makes links of a document lead somewhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retargeted {
    pub changes: Vec<Replacement>,
    /// Those that cannot name what they were to lead to in the signs they are written with. They stay.
    pub left: Vec<Link>,
}

impl Link {
    /// The target `to` in the signs of this link, if they can say it.
    fn write(&self, to: &str) -> Option<String> {
        let is_apart =
            |sign: char| matches!(sign, '[' | ']' | '|' | '#' | '^') || sign.is_control();
        match self.written {
            Written::Plain | Written::In(_) if to.contains(is_apart) => None,
            Written::Plain => Some(to.to_owned()),
            Written::In(Quote::Single) => Some(to.replace('\'', "''")),
            Written::In(Quote::Double) => Some(to.replace('\\', "\\\\").replace('"', "\\\"")),
            Written::Percent => Some(percent_encoded(to, |sign| {
                sign.is_whitespace() || matches!(sign, '(' | ')' | '"')
            })),
            Written::Angled => Some(percent_encoded(to, |_| false)),
        }
    }
}

/// What makes the `links` of `text`, whose metadata are `front`, lead where `to` says; those of which it says
/// nothing stay.
pub(crate) fn retargeted(
    text: &str,
    front: Option<&Front>,
    links: &[Link],
    mut to: impl FnMut(&Link) -> Option<String>,
) -> Retargeted {
    let mut left = Vec::new();
    let mut asked = Vec::new();
    for link in links {
        let Some(new) = to(link) else {
            continue;
        };
        match link.write(&new) {
            Some(text) => asked.push(Asked {
                link,
                change: Replacement {
                    at: link.target_span,
                    text,
                },
            }),
            None => left.push(link),
        }
    }
    asked.sort_by_key(|asked| asked.change.at);
    if let Some(front) = front {
        let head = asked.partition_point(|asked| asked.change.at.end <= front.span.end);
        let below = asked.split_off(head);
        let (said, unsaid) = said_by_front(text, front, asked);
        left.extend(unsaid.into_iter().map(|asked| asked.link));
        asked = said;
        asked.extend(below);
    }
    let mut changes: Vec<_> = asked.into_iter().map(|asked| asked.change).collect();
    changes.dedup_by_key(|change| change.at);
    Retargeted {
        changes,
        left: left.into_iter().cloned().collect(),
    }
}

/// A link and what makes it lead somewhere else.
#[derive(Clone)]
struct Asked<'n> {
    link: &'n Link,
    change: Replacement,
}

/// What is `asked` of the metadata, parted into that with which they still say the same but for their links,
/// and the rest: without quotes YAML takes some signs for its own.
fn said_by_front<'n>(
    text: &str,
    front: &Front,
    mut asked: Vec<Asked<'n>>,
) -> (Vec<Asked<'n>>, Vec<Asked<'n>>) {
    /// How often the metadata are read again at most. What is not judged by then counts as unsaid.
    const MOST: usize = 256;
    let (mut said, mut unsaid) = (Vec::new(), Vec::new());
    if front.entries.is_empty() {
        return (asked, unsaid);
    }
    let head = text.get(..front.span.end).unwrap_or_default();
    let mut left = MOST;
    let mut is_sound = |said: &[Asked<'_>], more: &[Asked<'_>]| {
        left = left.checked_sub(1)?;
        let changes = said.iter().chain(more).map(|asked| asked.change.clone());
        let new = replaced(head, &changes.collect::<Vec<_>>());
        Some(says_the_same(&new, front))
    };
    while !asked.is_empty() && is_sound(&said, &asked) != Some(true) {
        let (mut sound, mut broken) = (0, asked.len());
        while broken - sound > 1 {
            let middle = sound.midpoint(broken);
            match is_sound(&said, asked.get(..middle).unwrap_or_default()) {
                Some(true) => sound = middle,
                Some(false) => broken = middle,
                None => {
                    unsaid.extend(asked);
                    return (said, unsaid);
                }
            }
        }
        let behind = asked.split_off(broken);
        unsaid.extend(asked.pop());
        said.append(&mut asked);
        asked = behind;
    }
    said.append(&mut asked);
    (said, unsaid)
}

/// Whether the metadata `new` can be read and have the keys of `front`, whatever their links lead to.
fn says_the_same(new: &str, front: &Front) -> bool {
    let (read, _, fault) = front_of(new);
    let keys = |front: &Front| -> Vec<String> {
        let entries = front.entries.iter();
        entries.map(|entry| without_targets(&entry.key)).collect()
    };
    fault.is_none() && read.is_some_and(|read| keys(&read) == keys(front))
}

/// `words` with nothing in place of what each `[[…]]` in them leads to.
fn without_targets(words: &str) -> String {
    let mut parts = words.split("[[");
    let mut kept = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let end = part.find(['|', '#', ']']).unwrap_or(0);
        kept.push_str("[[");
        kept.push_str(part.get(end..).unwrap_or_default());
    }
    kept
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

    /// The link once its end is read; `definition` says what the definition of a label leads to.
    pub(crate) fn closed(
        self,
        text: &str,
        is_struck: bool,
        definition: impl FnOnce(&str) -> Option<WrittenTarget>,
    ) -> Option<Link> {
        let written = match self.kind {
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
                WrittenTarget::at(text, Span::new(start, self.span.end))
            }
            LinkType::Reference | LinkType::Collapsed | LinkType::Shortcut => {
                definition(&self.label)?
            }
        };
        if leads_out(&self.target) || written.said != self.target {
            return None;
        }
        let shown = Span::new(self.span.start + 1 + usize::from(self.is_embed), self.holds);
        let (path, place) = self.target.split_once('#').unwrap_or((&self.target, ""));
        let (path, _query) = path.split_once('?').unwrap_or((path, ""));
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
            target_span: written.name,
            written: written.by,
        })
    }
}

/// The target of a Markdown link as it is written.
#[derive(Debug, Clone)]
pub(crate) struct WrittenTarget {
    /// Without the query and the place that follow it.
    name: Span,
    by: Written,
    /// What all of it says.
    said: String,
}

impl WrittenTarget {
    /// The target at the head of `within`.
    fn at(text: &str, within: Span) -> Self {
        let words = within.of(text);
        let mut rest = words.trim_start_matches(is_space);
        // On its next line a quote begins with its signs again.
        if words
            .get(..words.len() - rest.len())
            .is_some_and(|space| space.contains('\n'))
        {
            rest = rest.trim_start_matches(|sign: char| sign == '>' || is_space(sign));
        }
        let (rest, by) = match rest.strip_prefix('<') {
            Some(angled) => (angled, Written::Angled),
            None => (rest, Written::Percent),
        };
        let end = unescaped(rest, |sign, open| match by {
            Written::Angled => sign == '>',
            Written::Plain | Written::In(_) | Written::Percent => {
                sign <= ' ' || (sign == ')' && open == 0)
            }
        });
        let (said, name) = said_by(rest.get(..end).unwrap_or_default());
        let start = within.end - rest.len();
        Self {
            name: Span::new(start, start + name),
            by,
            said,
        }
    }

    /// The target of the definition that stands at `place`.
    pub(crate) fn defined(text: &str, place: Span) -> Option<Self> {
        let words = place.of(text);
        let label = words.find('[')? + 1;
        let end = label + unescaped(words.get(label..)?, |sign, _| sign == ']');
        let behind = words.get(end..)?.strip_prefix("]:")?;
        Some(Self::at(
            text,
            Span::new(place.end - behind.len(), place.end),
        ))
    }
}

/// Whether Markdown takes the sign for space around a target: it knows none beyond ASCII.
const fn is_space(sign: char) -> bool {
    matches!(sign, '\t'..='\r' | ' ')
}

/// What a target says in Markdown, and how much of it stands before its query or its place.
fn said_by(target: &str) -> (String, usize) {
    let mut said = String::with_capacity(target.len());
    let mut name = None;
    let mut rest = target;
    while let Some(sign) = rest.chars().next() {
        let escaped = rest
            .strip_prefix('\\')
            .and_then(|behind| behind.chars().next())
            .filter(char::is_ascii_punctuation);
        let (sign, length) = match (sign, escaped) {
            (_, Some(escaped)) => (String::from(escaped), 2),
            ('&', None) => named_sign(rest).unwrap_or((String::from('&'), 1)),
            (sign, None) => (String::from(sign), sign.len_utf8()),
        };
        if name.is_none() && sign.contains(['#', '?']) {
            name = Some(target.len() - rest.len());
        }
        said.push_str(&sign);
        rest = rest.get(length..).unwrap_or_default();
    }
    (said, name.unwrap_or(target.len()))
}

/// The sign that `words` begin with by its name, as `&amp;` or `&#38;`, and how long the name is.
fn named_sign(words: &str) -> Option<(String, usize)> {
    const LONGEST: usize = 40;
    let end = words.bytes().take(LONGEST).position(|sign| sign == b';')?;
    let name = words.get(..=end)?;
    let is_name = name
        .bytes()
        .all(|sign| sign.is_ascii_alphanumeric() || b"&#;".contains(&sign));
    if !is_name {
        return None;
    }
    let mut said = String::new();
    for event in Parser::new(name) {
        if let Event::Text(words) = event {
            said.push_str(&words);
        }
    }
    (!said.is_empty() && said != name).then_some((said, name.len()))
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
    let unquoted = |words: String| by.and_then(|by| by.unquoted(&words)).unwrap_or(words);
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

/// Where the first sign stands that ends something, told how many parentheses are open before it. Only a sign of
/// punctuation can be escaped.
fn unescaped(words: &str, ends: impl Fn(char, usize) -> bool) -> usize {
    let mut open = 0_usize;
    let mut is_escaped = false;
    for (at, sign) in words.char_indices() {
        if std::mem::take(&mut is_escaped) && sign.is_ascii_punctuation() {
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

/// `path` without the signs that a link, Markdown around it or a table takes for its own, and those that
/// `is_encoded` names.
fn percent_encoded(path: &str, is_encoded: impl Fn(char) -> bool) -> String {
    let mut encoded = String::with_capacity(path.len());
    for (at, sign) in path.char_indices() {
        let is_own = "%#?:&<>\\`|".contains(sign) || sign.is_control();
        // Two of them at the head name a host.
        let is_of_host = at == 0 && path.starts_with("//");
        if is_own || is_of_host || is_encoded(sign) {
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
