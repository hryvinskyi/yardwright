//! JSON that is read part by part, for files that are too large to be held as a tree.

use std::borrow::Cow;
use std::ops::Range;

/// How deep lists and tables may stand in each other.
const DEEPEST: usize = 128;

/// One part of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Part<'t> {
    /// A list or a table begins.
    Begin {
        is_table: bool,
    },
    /// The innermost one ends.
    End,
    /// The key of the value that follows.
    Key(Cow<'t, str>),
    Text(Cow<'t, str>),
    /// A number, `true`, `false` or `null`, as it is written.
    Other(&'t str),
}

/// Why a text cannot be read on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Broken {
    #[error("the text is no JSON")]
    NoJson,
    #[error("the text is nested too deep")]
    TooDeep,
}

/// What may come next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Value,
    /// A value, or the end of a list that is empty.
    FirstValue,
    Key,
    /// A key, or the end of a table that is empty.
    FirstKey,
    /// A comma, or the end of what the value stands in.
    Behind,
}

/// Reads a text from its beginning to its end.
#[derive(Debug)]
pub(crate) struct Stream<'t> {
    text: &'t str,
    /// Where the last part stands.
    at: Range<usize>,
    next: Next,
    /// What the present place is in: whether each is a table.
    above: Vec<bool>,
}

impl<'t> Stream<'t> {
    pub(crate) const fn new(text: &'t str) -> Self {
        Self {
            text,
            at: 0..0,
            next: Next::Value,
            above: Vec::new(),
        }
    }

    /// Where the part stands that was read last, or what broke the reading.
    pub(crate) fn span(&self) -> Range<usize> {
        self.at.clone()
    }

    /// Reads the next part; none at the end of the text.
    ///
    /// # Errors
    /// [`Broken`] when no JSON follows.
    pub(crate) fn part(&mut self) -> Result<Option<Part<'t>>, Broken> {
        let mut first = self.sign();
        if self.next == Next::Behind {
            let Some(is_table) = self.above.last().copied() else {
                return if first.is_none() {
                    Ok(None)
                } else {
                    Err(Broken::NoJson)
                };
            };
            if first == Some(b',') {
                self.at.end += 1;
                self.next = if is_table { Next::Key } else { Next::Value };
                first = self.sign();
            }
        }
        let first = first.ok_or(Broken::NoJson)?;
        match (self.next, first) {
            (Next::Behind | Next::FirstKey, b'}') => self.end(true),
            (Next::Behind | Next::FirstValue, b']') => self.end(false),
            (Next::Key | Next::FirstKey, b'"') => {
                let key = self.string()?;
                let own = self.at.clone();
                if self.sign() != Some(b':') {
                    return Err(Broken::NoJson);
                }
                self.at = own.start..self.at.end + 1;
                self.next = Next::Value;
                Ok(Some(Part::Key(key)))
            }
            (Next::Value | Next::FirstValue, first) => self.value(first).map(Some),
            (Next::Behind | Next::Key | Next::FirstKey, _) => Err(Broken::NoJson),
        }
    }

    fn value(&mut self, first: u8) -> Result<Part<'t>, Broken> {
        if matches!(first, b'{' | b'[') {
            if self.above.len() == DEEPEST {
                return Err(Broken::TooDeep);
            }
            self.at.end += 1;
            let is_table = first == b'{';
            self.above.push(is_table);
            self.next = if is_table {
                Next::FirstKey
            } else {
                Next::FirstValue
            };
            return Ok(Part::Begin { is_table });
        }
        self.next = Next::Behind;
        if first == b'"' {
            return self.string().map(Part::Text);
        }
        let rest = self.rest();
        let ends = |letter: char| ",]}".contains(letter) || letter.is_ascii_whitespace();
        let own = rest.split(ends).next().unwrap_or_default();
        serde_json::from_str::<serde_json::Value>(own).map_err(|_| Broken::NoJson)?;
        self.at.end += own.len();
        Ok(Part::Other(own))
    }

    fn end(&mut self, is_table: bool) -> Result<Option<Part<'t>>, Broken> {
        if self.above.pop() != Some(is_table) {
            return Err(Broken::NoJson);
        }
        self.at.end += 1;
        self.next = Next::Behind;
        Ok(Some(Part::End))
    }

    fn string(&mut self) -> Result<Cow<'t, str>, Broken> {
        let rest = self.rest();
        let mut is_escaped = false;
        let mut has_escapes = false;
        let letters = rest.bytes().enumerate().skip(1);
        let end = letters.map(|(place, letter)| {
            let is_end = letter == b'"' && !is_escaped;
            is_escaped = letter == b'\\' && !is_escaped;
            has_escapes |= is_escaped;
            (place, is_end)
        });
        let end = end.into_iter().find(|(_, is_end)| *is_end);
        let (end, _) = end.ok_or(Broken::NoJson)?;
        self.at.end += end + 1;
        if has_escapes {
            let own = rest.get(..=end).ok_or(Broken::NoJson)?;
            let text: String = serde_json::from_str(own).map_err(|_| Broken::NoJson)?;
            return Ok(Cow::Owned(text));
        }
        rest.get(1..end).map(Cow::Borrowed).ok_or(Broken::NoJson)
    }

    /// Goes to the next sign that says something.
    fn sign(&mut self) -> Option<u8> {
        let rest = self.rest().as_bytes();
        let blanks = rest.iter().position(|sign| !sign.is_ascii_whitespace());
        let start = self.at.end + blanks.unwrap_or(rest.len());
        self.at = start..start;
        self.text.as_bytes().get(start).copied()
    }

    fn rest(&self) -> &'t str {
        self.text.get(self.at.end..).unwrap_or_default()
    }
}
