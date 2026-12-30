//! JSON with the place of everything it says.

use std::borrow::Cow;
use std::ops::Range;

/// A value.
#[derive(Debug, Clone)]
pub(super) struct Json<'t> {
    kind: Kind<'t>,
    at: Range<usize>,
}

#[derive(Debug, Clone)]
enum Kind<'t> {
    Text(Cow<'t, str>),
    List(Vec<Json<'t>>),
    Table(Vec<Entry<'t>>),
    /// A number, `true`, `false` or `null`.
    Other,
}

/// A key of a table with its value.
#[derive(Debug, Clone)]
pub(super) struct Entry<'t> {
    key: Cow<'t, str>,
    key_at: Range<usize>,
    pub(super) value: Json<'t>,
}

/// Why a text is no JSON.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub(super) struct JsonError {
    reason: String,
    /// Where the text breaks the rules.
    pub(super) at: Range<usize>,
}

impl<'t> Json<'t> {
    /// Parses a text.
    ///
    /// # Errors
    /// [`JsonError`] when it breaks the rules of JSON or is nested deeper than any manifest is.
    pub(super) fn parse(text: &'t str) -> Result<Self, JsonError> {
        // This tells what is wrong, and that the text is not too deep to be read by a function that
        // calls itself. What is left to do is to find the places.
        serde_json::from_str::<serde_json::Value>(text).map_err(|error| {
            let at = offset(text, error.line(), error.column());
            JsonError {
                reason: error.to_string(),
                at: at..at,
            }
        })?;
        let mut reading = Reading { text, at: 0 };
        reading.value().ok_or_else(|| JsonError {
            reason: "the text ends within a value".to_owned(),
            at: reading.at..reading.at,
        })
    }

    pub(super) fn span(&self) -> Range<usize> {
        self.at.clone()
    }

    pub(super) const fn is_table(&self) -> bool {
        matches!(self.kind, Kind::Table(_))
    }

    pub(super) fn text(&self) -> Option<&str> {
        match &self.kind {
            Kind::Text(text) => Some(text),
            Kind::List(_) | Kind::Table(_) | Kind::Other => None,
        }
    }

    /// The entries of a table; none for anything else.
    pub(super) fn entries(&self) -> &[Entry<'t>] {
        match &self.kind {
            Kind::Table(entries) => entries,
            Kind::Text(_) | Kind::List(_) | Kind::Other => &[],
        }
    }

    /// The values of a list; none for anything else.
    pub(super) fn values(&self) -> &[Self] {
        match &self.kind {
            Kind::List(values) => values,
            Kind::Text(_) | Kind::Table(_) | Kind::Other => &[],
        }
    }

    /// The value of a key. Of two of one name the later one counts.
    pub(super) fn get(&self, key: &str) -> Option<&Self> {
        let mut entries = self.entries().iter().rev();
        let found = entries.find(|entry| entry.key == key);
        found.map(|entry| &entry.value)
    }

    /// The text itself, or those of a list, each with its place.
    pub(super) fn texts(&self) -> Vec<(&str, Range<usize>)> {
        std::iter::once(self)
            .chain(self.values())
            .filter_map(|one| Some((one.text()?, one.span())))
            .collect()
    }
}

impl Entry<'_> {
    pub(super) fn key(&self) -> &str {
        &self.key
    }

    pub(super) fn key_span(&self) -> Range<usize> {
        self.key_at.clone()
    }
}

/// Reads a text that is known to be JSON.
struct Reading<'t> {
    text: &'t str,
    at: usize,
}

impl<'t> Reading<'t> {
    fn value(&mut self) -> Option<Json<'t>> {
        self.blanks();
        let start = self.at;
        let kind = match self.next()? {
            '"' => Kind::Text(self.string()?),
            '[' => {
                self.at += 1;
                let mut values = Vec::new();
                while !self.ends_with(']')? {
                    values.push(self.value()?);
                }
                Kind::List(values)
            }
            '{' => {
                self.at += 1;
                let mut entries = Vec::new();
                while !self.ends_with('}')? {
                    let start = self.at;
                    let key = self.string()?;
                    let key_at = start..self.at;
                    self.blanks();
                    // The colon.
                    self.at += 1;
                    let value = self.value()?;
                    entries.push(Entry { key, key_at, value });
                }
                Kind::Table(entries)
            }
            _ => {
                let rest = self.rest();
                let ends = |letter: char| ",]}".contains(letter) || letter.is_whitespace();
                self.at += rest.find(ends).unwrap_or(rest.len());
                Kind::Other
            }
        };
        let at = start..self.at;
        Some(Json { kind, at })
    }

    /// Goes to the next value of a list or a table, or past its end.
    fn ends_with(&mut self, end: char) -> Option<bool> {
        self.blanks();
        if self.next()? == ',' {
            self.at += 1;
            self.blanks();
        }
        let ends = self.next()? == end;
        if ends {
            self.at += 1;
        }
        Some(ends)
    }

    fn string(&mut self) -> Option<Cow<'t, str>> {
        let rest = self.rest();
        let mut is_escaped = false;
        let mut has_escapes = false;
        let (length, _) = rest.char_indices().skip(1).find(|(_, letter)| {
            let is_end = *letter == '"' && !is_escaped;
            is_escaped = *letter == '\\' && !is_escaped;
            has_escapes |= is_escaped;
            is_end
        })?;
        self.at += length + 1;
        if has_escapes {
            let text: String = serde_json::from_str(rest.get(..=length)?).ok()?;
            return Some(Cow::Owned(text));
        }
        Some(Cow::Borrowed(rest.get(1..length)?))
    }

    fn rest(&self) -> &'t str {
        self.text.get(self.at..).unwrap_or_default()
    }

    fn next(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn blanks(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }
}

/// The offset of a line and a column, both counted from one.
fn offset(text: &str, line: usize, column: usize) -> usize {
    let before = text.split_inclusive('\n').take(line.saturating_sub(1));
    let start: usize = before.map(str::len).sum();
    text.floor_char_boundary(start + column.saturating_sub(1))
}
