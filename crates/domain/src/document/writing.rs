//! What a document takes, and what is done to a text before it is kept.

use super::kept::Document;
use super::path::DocumentKind;

const MIB: u64 = 1024 * 1024;

/// The fewest paragraphs whose loss is much.
const MUCH: usize = 4;

impl DocumentKind {
    /// The most bytes that somebody may send for one document.
    pub const fn most_bytes(self) -> u64 {
        match self {
            Self::Note => MIB,
            Self::File => 10 * MIB,
        }
    }
}

impl Document {
    /// The most documents of one project, without the removed ones.
    pub const MOST_IN_PROJECT: u64 = 50_000;
}

/// A text as it is kept: lines end with `\n`, and no mark of the order of its bytes stands before it. Says
/// whether it came otherwise.
pub fn straightened(text: String) -> (String, bool) {
    let body = text.trim_start_matches('\u{feff}');
    if body.len() == text.len() && !text.contains("\r\n") {
        return (text, false);
    }
    let mut straight = String::with_capacity(body.len());
    for line in body.split_inclusive('\n') {
        if let Some(said) = line.strip_suffix('\n') {
            straight.push_str(said.trim_end_matches('\r'));
            straight.push('\n');
        } else {
            straight.push_str(line);
        }
    }
    (straight, true)
}

/// Whether a new text that has `gone` of the `had` paragraphs no more looks like one that was cut off by
/// mistake.
pub const fn loses_much(gone: usize, had: usize) -> bool {
    gone >= MUCH && gone > had / 2
}

#[cfg(test)]
#[path = "writing_tests.rs"]
mod tests;
