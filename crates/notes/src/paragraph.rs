//! The smallest piece of a document that is judged and changed, and how it is known again.

use std::collections::HashMap;
use std::fmt;

use sha2::{Digest, Sha256};

use crate::place::Span;
use crate::walk::{BlockKind, CodeText, Dress, Walked};

/// A paragraph: a piece of text, an outermost item of a list with all below it, a table, a block of code, a
/// quote, a footnote or a block of HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paragraph {
    pub kind: ParagraphKind,
    pub span: Span,
    /// The section it stands in, by its number.
    pub section: Option<usize>,
    pub fingerprint: Fingerprint,
    /// Which one it is of those with this fingerprint under the same headings, the first being 0.
    pub nth: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParagraphKind {
    Text,
    Item,
    Table,
    Code,
    Quote,
    Footnote,
    Html,
}

impl ParagraphKind {
    pub(crate) const fn of(block: BlockKind) -> Option<Self> {
        match block {
            BlockKind::Heading(_) => None,
            BlockKind::Text => Some(Self::Text),
            BlockKind::Item => Some(Self::Item),
            BlockKind::Table => Some(Self::Table),
            BlockKind::Code => Some(Self::Code),
            BlockKind::Quote => Some(Self::Quote),
            BlockKind::Footnote => Some(Self::Footnote),
            BlockKind::Html => Some(Self::Html),
        }
    }
}

/// What a paragraph says, whatever its lines and its spaces are.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Fingerprint([u8; 32]);

impl Fingerprint {
    fn of(words: &str) -> Self {
        Self(Sha256::digest(words.as_bytes()).into())
    }

    /// Reads one as it is shown: 64 lowercase hexadecimal digits.
    pub fn parse(text: &str) -> Option<Self> {
        let digit = |digit: u8| match digit {
            b'0'..=b'9' => Some(digit - b'0'),
            b'a'..=b'f' => Some(digit - b'a' + 10),
            _ => None,
        };
        let mut bytes = [0; 32];
        let (pairs, rest) = text.as_bytes().as_chunks::<2>();
        if pairs.len() != bytes.len() || !rest.is_empty() {
            return None;
        }
        for (byte, [high, low]) in bytes.iter_mut().zip(pairs) {
            *byte = digit(*high)? * 16 + digit(*low)?;
        }
        Some(Self(bytes))
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fingerprint({self})")
    }
}

/// Numbers the paragraphs that nothing tells apart; `place` names the headings above each.
pub(crate) fn number(paragraphs: &mut [Paragraph], place: impl Fn(Option<usize>) -> usize) {
    let mut seen: HashMap<(usize, Fingerprint), usize> = HashMap::new();
    for paragraph in paragraphs {
        let count = seen
            .entry((place(paragraph.section), paragraph.fingerprint))
            .or_default();
        paragraph.nth = *count;
        *count += 1;
    }
}

/// The fingerprint of the paragraph at `span`, which begins its item in `kind`.
pub(crate) fn fingerprint(
    text: &str,
    walked: &Walked,
    kind: ParagraphKind,
    span: Span,
) -> Fingerprint {
    let mut words = Words::new(kind == ParagraphKind::Table);
    let mut at = span.start;
    let from = walked
        .dress
        .partition_point(|(dress, _)| dress.start < span.start);
    let dress = walked.dress.get(from..).unwrap_or_default().iter();
    let mut dress = dress
        .take_while(|(dress, _)| dress.start < span.end)
        .peekable();
    let from = walked
        .codes
        .partition_point(|code| code.span.start < span.start);
    let codes = walked.codes.get(from..).unwrap_or_default().iter();
    let mut codes = codes
        .take_while(|code| code.span.start < span.end)
        .peekable();
    loop {
        let next_code = codes.peek().map_or(span.end, |code| code.span.start);
        if let Some((off, kind)) = dress.next_if(|(off, _)| off.start < next_code) {
            if off.start >= at {
                words.push(Span::new(at, off.start).of(text));
                // An item of an item is told from the words before it.
                if *kind == Dress::Item && off.start > span.start {
                    words.push(" - ");
                }
            }
            at = at.max(off.end);
            continue;
        }
        words.push(Span::new(at, next_code).of(text));
        at = at.max(next_code);
        let Some(CodeText {
            span: code,
            language,
            text,
        }) = codes.next()
        else {
            break;
        };
        words.push_code(language, text);
        at = at.max(code.end);
    }
    Fingerprint::of(words.said.trim_end())
}

/// Words with one space between them.
struct Words {
    said: String,
    is_table: bool,
}

impl Words {
    const fn new(is_table: bool) -> Self {
        Self {
            said: String::new(),
            is_table,
        }
    }

    fn push(&mut self, words: &str) {
        for sign in words.chars() {
            if sign.is_whitespace() {
                let is_apart = self.said.is_empty()
                    || self.said.ends_with([' ', '\n'])
                    || (self.is_table && self.said.ends_with('|'));
                if !is_apart {
                    self.said.push(' ');
                }
                continue;
            }
            if self.is_table && sign == '|' && self.said.ends_with(' ') {
                self.said.pop();
            }
            self.said.push(sign);
        }
    }

    /// Code as it is, on lines of its own.
    fn push_code(&mut self, language: &str, code: &str) {
        let code = code.replace("\r\n", "\n");
        let (language, code) = (language.trim(), code.trim_end());
        self.said.truncate(self.said.trim_end().len());
        // By the lengths nothing that the code says looks like its end.
        let (of_language, of_code) = (language.len(), code.len());
        self.said.push_str(&format!(
            "\n```{of_language} {of_code}\n{language}\n{code}\n"
        ));
    }
}
