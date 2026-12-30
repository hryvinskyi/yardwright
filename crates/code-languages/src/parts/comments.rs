//! Comments that are there for tools: the tags in them, and a text read piece by piece.

use yw_code_model::place::Span;

use super::source::Source;

/// A tag of a comment with the text behind it.
#[derive(Debug, Clone, Copy)]
pub struct Tag<'t> {
    /// Its name, without the sign before it.
    pub name: &'t str,
    /// What stands behind the name, up to the next tag.
    pub text: &'t str,
    /// Where the text starts in the file.
    pub start: usize,
    /// Where the tag starts in the file.
    pub tag_start: usize,
}

/// Where a tag may begin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagsBegin {
    /// At the beginning of a line.
    Lines,
    /// Behind any white space that is not between braces.
    Words,
}

/// The tags of a comment that starts at an offset of the file; none of a comment that is not there
/// for tools.
pub fn tags(comment: &str, start: usize, begin: TagsBegin) -> Vec<Tag<'_>> {
    const OPENS: &str = "/**";
    let mut found = Vec::new();
    let Some(inner) = comment
        .strip_prefix(OPENS)
        .map(|rest| rest.strip_suffix("*/").unwrap_or(rest))
    else {
        return found;
    };
    let first = start + OPENS.len();
    let mut open: Option<usize> = None;
    let mut is_begin = true;
    let mut braces = 0_usize;
    for (at, letter) in inner.char_indices() {
        if letter == '@' && is_begin {
            if let Some(from) = open.replace(at) {
                found.extend(tag(inner, from, at, first));
            }
            braces = 0;
        }
        match letter {
            '{' => braces += 1,
            '}' => braces = braces.saturating_sub(1),
            _ => {}
        }
        is_begin = match begin {
            TagsBegin::Lines => {
                letter == '\n' || (is_begin && (letter == '*' || letter.is_whitespace()))
            }
            TagsBegin::Words => {
                letter.is_whitespace() && braces == 0 || (is_begin && letter == '*')
            }
        };
    }
    if let Some(from) = open {
        found.extend(tag(inner, from, inner.len(), first));
    }
    found
}

/// The tag between two places of a comment.
fn tag(inner: &str, from: usize, to: usize, first: usize) -> Option<Tag<'_>> {
    let whole = inner.get(from..to)?.trim_end();
    let word = whole.split(char::is_whitespace).next()?;
    Some(Tag {
        name: word.strip_prefix('@')?,
        text: whole.strip_prefix(word)?,
        start: first + from + word.len(),
        tag_start: first + from,
    })
}

impl Tag<'_> {
    /// Where the text ends in the file.
    pub const fn end(&self) -> usize {
        self.start + self.text.len()
    }

    /// Where the text stands.
    pub fn span(&self, source: &Source<'_>) -> Span {
        source.between(self.start, self.end())
    }
}

/// A text of a comment, and how far it was read.
#[derive(Debug, Clone, Copy)]
pub struct Cursor<'t> {
    text: &'t str,
    /// Where the text starts in the file.
    start: usize,
    /// How far it was read.
    pub at: usize,
}

impl<'t> Cursor<'t> {
    /// The beginning of a text that starts at an offset of the file.
    pub const fn new(text: &'t str, start: usize) -> Self {
        Self { text, start, at: 0 }
    }

    /// What was not read yet.
    pub fn rest(&self) -> &'t str {
        self.text.get(self.at..).unwrap_or_default()
    }

    /// Passes a mark if it stands here.
    pub fn eat(&mut self, mark: &str) -> bool {
        let is_here = self.rest().starts_with(mark);
        if is_here {
            self.at += mark.len();
        }
        is_here
    }

    /// Passes so many bytes and gives them; none when there are none.
    pub fn take(&mut self, length: usize) -> Option<&'t str> {
        let taken = self.rest().get(..length).filter(|own| !own.is_empty())?;
        self.at += length;
        Some(taken)
    }

    /// Passes white space, and the star that begins a line of the comment.
    pub fn blanks(&mut self) {
        let rest = self.rest();
        let mut is_begin_of_line = false;
        let end = rest.char_indices().find(|(_, letter)| {
            let is_blank = letter.is_whitespace() || (is_begin_of_line && *letter == '*');
            is_begin_of_line = *letter == '\n' || (is_begin_of_line && letter.is_whitespace());
            !is_blank
        });
        self.at += end.map_or(rest.len(), |(at, _)| at);
    }

    /// Passes what stands between brackets, if one of `<`, `(` and `{` opens here. None when it is
    /// never closed.
    pub fn skip_brackets(&mut self) -> Option<()> {
        if !self.rest().starts_with(['<', '(', '{']) {
            return Some(());
        }
        let mut open = 0_usize;
        let mut before = ' ';
        for (at, letter) in self.rest().char_indices() {
            match letter {
                // An arrow closes nothing.
                '>' if before == '=' => {}
                '<' | '(' | '{' => open += 1,
                '>' | ')' | '}' => open -= 1,
                _ => {}
            }
            before = letter;
            if open == 0 {
                self.at += at + letter.len_utf8();
                return Some(());
            }
        }
        None
    }

    /// Where the text from a place up to here stands in the file.
    pub fn span_from(&self, from: usize, source: &Source<'_>) -> Span {
        source.between(self.start + from, self.start + self.at)
    }
}
