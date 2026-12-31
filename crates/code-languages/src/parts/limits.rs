//! How large the pieces of facts may be, and what becomes of larger ones.

use yw_code_model::digest::Digest;
use yw_code_model::facts::{Condition, MOST_NAME_BYTES, MOST_TEXT_BYTES};

/// The largest file that is read, in bytes. What is larger was written by a program, and its facts
/// would be of no use to a reader.
pub const MOST_FILE_BYTES: usize = 2 * 1024 * 1024;

/// The largest document of an interface that is read, in bytes. A program often writes these too, and
/// what they describe is of use all the same.
pub const MOST_DOCUMENT_BYTES: usize = 16 * 1024 * 1024;

/// How many places a name may lead to. One that may lead to more says nothing.
pub const MOST_CANDIDATES: usize = 64;

/// How many modules may lie inside each other in a path. A longer path leads nowhere.
pub const MOST_SEGMENTS: usize = 64;

/// The beginning of a text, at most as long as a text among the facts may be.
pub fn shortened(text: &str) -> String {
    beginning(text, MOST_TEXT_BYTES).to_owned()
}

/// The longest beginning of a text that has at most `most` bytes and ends between two characters.
fn beginning(text: &str, most: usize) -> &str {
    text.get(..text.floor_char_boundary(most)).unwrap_or(text)
}

/// Whether facts can hold a name.
pub fn is_name(text: &str) -> bool {
    !text.is_empty() && text.len() <= MOST_NAME_BYTES
}

/// A condition by its text. One that is too long keeps its beginning, and the digest of all of it, so
/// that two that differ stay two.
pub fn condition(text: &str) -> Condition {
    let whole = Condition::of(text);
    if whole.as_str().len() <= MOST_TEXT_BYTES {
        return whole;
    }
    let digest = format!("#{}", Digest::of(whole.as_str().as_bytes()));
    let kept = beginning(whole.as_str(), MOST_TEXT_BYTES - digest.len());
    Condition::of(&format!("{kept}{digest}"))
}
