//! A document that is written in YAML.

use std::collections::BTreeMap;

use saphyr_parser::{Event, ParseOptions, Parser, ScalarStyle};

use super::tree::{Builder, DEEPEST, Node, NodeId, Tree, Unreadable};

/// After how many characters the place of the next one is kept.
const STEP: usize = 64;

/// Where the characters of a text stand in its bytes.
struct Places<'t> {
    text: &'t str,
    /// The place of every [`STEP`]th character.
    marks: Vec<usize>,
}

/// The tree of a text. An alias is the part that it leads to and no copy of it.
///
/// # Errors
/// [`Unreadable`] when it is no YAML of one document whose keys are texts, or over a limit.
pub(super) fn read(text: &str) -> Result<Tree<'_>, Unreadable> {
    let places = Places::of(text);
    let options = ParseOptions::default().max_block_depth(DEEPEST);
    let mut parser = Parser::new_from_str_with_options(text, options);
    let mut builder = Builder::default();
    let mut anchors: BTreeMap<usize, NodeId> = BTreeMap::new();
    // The anchors of the lists and tables whose ends were not met yet.
    let mut above = Vec::new();
    while let Some(event) = parser.next_event() {
        let (event, span) = event.map_err(|error| {
            let at = places.byte(error.marker().index());
            Unreadable::grammar(&error.info(), at..at)
        })?;
        let at = places.byte(span.start.index())..places.byte(span.end.index());
        let refused = |refused| Unreadable::refused(refused, at.clone());
        let no_text = || Unreadable::grammar(&"a key is no text", at.clone());
        let (id, anchor) = match event {
            Event::Nothing | Event::StreamStart | Event::StreamEnd | Event::DocumentEnd => continue,
            Event::DocumentStart(_) => {
                if builder.has_root() {
                    let detail = "the file holds more than one document";
                    return Err(Unreadable::grammar(&detail, at));
                }
                continue;
            }
            Event::Scalar(text, _, anchor, _) if builder.awaits_key() => {
                if anchor != 0 {
                    let id = builder.add(Node::Text(text.clone())).map_err(refused)?;
                    anchors.insert(anchor, id);
                }
                builder.key(text, at);
                continue;
            }
            Event::Scalar(text, style, anchor, _) => {
                let is_plain = style == ScalarStyle::Plain;
                let node = match text.as_ref() {
                    "" | "~" | "null" | "Null" | "NULL" if is_plain => Node::Nothing,
                    own if is_plain && is_literal(own) => Node::Other(text),
                    _ => Node::Text(text),
                };
                (builder.add(node), anchor)
            }
            Event::Alias(_) | Event::SequenceStart(..) | Event::MappingStart(..)
                if builder.awaits_key() =>
            {
                return Err(no_text());
            }
            Event::Alias(anchor) => {
                let id = anchors.get(&anchor).ok_or_else(|| {
                    let detail = "an alias stands inside of what it leads to";
                    Unreadable::grammar(&detail, at.clone())
                })?;
                builder.put(*id);
                continue;
            }
            Event::SequenceStart(anchor, _) => {
                builder.begin(false).map_err(refused)?;
                above.push(anchor);
                continue;
            }
            Event::MappingStart(anchor, _) => {
                builder.begin(true).map_err(refused)?;
                above.push(anchor);
                continue;
            }
            Event::SequenceEnd | Event::MappingEnd => {
                (builder.end(), above.pop().unwrap_or_default())
            }
        };
        let id = id.map_err(refused)?;
        if anchor != 0 {
            anchors.insert(anchor, id);
        }
        builder.put(id);
    }
    builder
        .finish()
        .ok_or_else(|| Unreadable::grammar(&"the file holds no document", 0..0))
}

/// Whether a text without quotes is a number, `true` or `false`.
fn is_literal(text: &str) -> bool {
    let value = serde_json::from_str::<serde_json::Value>(text);
    value.is_ok_and(|value| value.is_number() || value.is_boolean())
}

impl<'t> Places<'t> {
    fn of(text: &'t str) -> Self {
        let marks = text.char_indices().step_by(STEP);
        Self {
            text,
            marks: marks.map(|(at, _)| at).collect(),
        }
    }

    /// Where a character stands, by its number; the end of the text for the one behind the last.
    fn byte(&self, number: usize) -> usize {
        let end = self.text.len();
        let from = self.marks.get(number / STEP).copied().unwrap_or(end);
        let rest = self.text.get(from..).unwrap_or_default();
        let own = rest.char_indices().nth(number % STEP);
        own.map_or(end, |(at, _)| from + at)
    }
}
