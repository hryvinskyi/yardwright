//! The metadata at the head of a document: YAML between two lines `---`.

use saphyr_parser::{Event, Parser, ScalarStyle};

use crate::fault::{Fault, FaultKind};
use crate::place::Span;

/// The most bytes of metadata that are read.
const MOST: usize = 64 * 1024;

/// The metadata of a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Front {
    /// With both lines `---`.
    pub span: Span,
    /// Without them.
    pub inside: Span,
    /// In their order; none where the metadata cannot be read.
    pub entries: Vec<Entry>,
    pub(crate) quoted: Vec<Quoted>,
}

/// A key of the metadata and what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    pub value: Value,
    /// Up to the next key.
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Word(String),
    Words(Vec<String>),
    /// Something deeper, which only its text says.
    Raw,
}

/// A value in quotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Quoted {
    pub(crate) span: Span,
    pub(crate) by: Quote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Quote {
    Single,
    Double,
}

impl Quote {
    /// What `words` say between such quotes; nothing where YAML does not read them.
    pub(crate) fn unquoted(self, words: &str) -> Option<String> {
        match self {
            Self::Single => Some(words.replace("''", "'")),
            Self::Double => {
                let quoted = format!("\"{words}\"");
                Parser::new_from_str(&quoted).find_map(|event| match event {
                    Ok((Event::Scalar(said, ..), _)) => Some(said.into_owned()),
                    Ok(_) | Err(_) => None,
                })
            }
        }
    }
}

impl Front {
    /// What the metadata say under `key`.
    pub fn value(&self, key: &str) -> Option<&Value> {
        self.entries
            .iter()
            .find(|entry| entry.key == key)
            .map(|entry| &entry.value)
    }
}

/// The metadata of `text`, where the rest of it begins, and what is wrong with them.
pub(crate) fn front_of(text: &str) -> (Option<Front>, usize, Option<Fault>) {
    let head = if text.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };
    let mut at = head;
    let mut inside = None;
    for line in text.get(head..).unwrap_or_default().split_inclusive('\n') {
        let next = at + line.len();
        match (inside, is_edge(line)) {
            (None, false) => return (None, head, None),
            (None, true) => inside = Some(next),
            (Some(_), false) => {}
            (Some(start), true) => {
                let inside = Span::new(start, at);
                let (entries, quoted, why) = match read(inside.of(text), start) {
                    Ok((entries, quoted)) => (entries, quoted, None),
                    Err(why) => (
                        Vec::new(),
                        Vec::new(),
                        Some(FaultKind::FrontUnreadable(why)),
                    ),
                };
                let front = Front {
                    span: Span::new(head, next),
                    inside,
                    entries,
                    quoted,
                };
                return (Some(front), next, why.map(|why| Fault { why, at: inside }));
            }
        }
        at = next;
    }
    let open = inside.map(|start| Fault {
        why: FaultKind::FrontOpen,
        at: Span::new(head, start),
    });
    (None, head, open)
}

fn is_edge(line: &str) -> bool {
    line.trim_end() == "---"
}

/// A value whose end is not read yet.
enum Open {
    List(Vec<Value>),
    /// The entries of a map, and the key whose value comes next.
    Map(Option<(String, usize)>),
}

/// The keys of the metadata `yaml`, which stand at the byte `from`.
fn read(yaml: &str, from: usize) -> Result<(Vec<Entry>, Vec<Quoted>), String> {
    if yaml.len() > MOST {
        return Err(format!("they are longer than {} KiB", MOST / 1024));
    }
    // The parser counts characters.
    let bytes: Vec<usize> = yaml
        .char_indices()
        .map(|(at, _)| from + at)
        .chain([from + yaml.len()])
        .collect();
    let byte = |index: usize| bytes.get(index).copied().unwrap_or(from + yaml.len());
    let mut entries: Vec<Entry> = Vec::new();
    let mut quoted = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    let mut is_ended = false;
    for event in Parser::new_from_str(yaml) {
        let (event, span) = event.map_err(|error| error.to_string())?;
        let place = Span::new(byte(span.start.index()), byte(span.end.index()));
        let done = match event {
            Event::Scalar(text, style, ..) => {
                quoted.extend(quote_of(style).map(|by| Quoted { span: place, by }));
                Value::Word(if place.is_empty() {
                    String::new()
                } else {
                    text.into_owned()
                })
            }
            Event::Alias(_) => Value::Raw,
            Event::SequenceStart(..) => {
                open.push(Open::List(Vec::new()));
                continue;
            }
            Event::MappingStart(..) => {
                open.push(Open::Map(None));
                continue;
            }
            Event::SequenceEnd => match open.pop() {
                Some(Open::List(values)) => words(values),
                Some(Open::Map(_)) | None => Value::Raw,
            },
            Event::MappingEnd => {
                open.pop();
                if open.is_empty() {
                    continue;
                }
                Value::Raw
            }
            Event::DocumentStart(_) if is_ended => {
                return Err("more follows after their end".to_owned());
            }
            Event::DocumentEnd => {
                is_ended = true;
                continue;
            }
            Event::Nothing | Event::StreamStart | Event::StreamEnd | Event::DocumentStart(_) => {
                continue;
            }
        };
        let is_top = open.len() == 1;
        match open.last_mut() {
            None => return Err("they are no list of keys with values".to_owned()),
            Some(Open::List(values)) => values.push(done),
            Some(Open::Map(key)) => match (key.take(), done) {
                (None, Value::Word(name)) => *key = Some((name, place.start)),
                (None, Value::Words(_) | Value::Raw) => *key = Some((String::new(), place.start)),
                (Some((key, start)), value) if is_top => {
                    if let Some(before) = entries.last_mut() {
                        before.span.end = start;
                    }
                    let span = Span::new(start, from + yaml.len());
                    entries.push(Entry { key, value, span });
                }
                (Some(_), _) => {}
            },
        }
    }
    Ok((entries, quoted))
}

/// A list as its words, if it holds nothing else.
fn words(values: Vec<Value>) -> Value {
    let words = values.into_iter().map(|value| match value {
        Value::Word(word) => Some(word),
        Value::Words(_) | Value::Raw => None,
    });
    words
        .collect::<Option<Vec<_>>>()
        .map_or(Value::Raw, Value::Words)
}

const fn quote_of(style: ScalarStyle) -> Option<Quote> {
    match style {
        ScalarStyle::SingleQuoted => Some(Quote::Single),
        ScalarStyle::DoubleQuoted => Some(Quote::Double),
        ScalarStyle::Plain | ScalarStyle::Literal | ScalarStyle::Folded => None,
    }
}

#[cfg(test)]
#[path = "front_tests.rs"]
mod tests;
