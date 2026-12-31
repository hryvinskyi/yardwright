//! The text of a settings file as a form of the browser changes it: key by key, so that the comments, the
//! order and the ends of the lines stay as the person wrote them. It knows no file by its name: whoever
//! asks says which one it is about.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

mod cut;
mod place;

use serde::Serialize;
use sha2::{Digest as _, Sha256};
use thiserror::Error;
use toml_edit::{DocumentMut, Value};

pub use cut::{Cut, opens_blank, part_above, without};
pub use place::Place;

/// Why a text was not changed, as the end of a sentence that begins with the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TextRefused {
    /// The editor writes every line with one kind of end.
    #[error("ends some of its lines as on Windows and others not: give them all the same end")]
    LineEnds,
    /// It is written in a way in which the change would reach what is not to be changed.
    #[error("is written in a way that yw cannot change without touching the rest of it")]
    Unsafe,
}

/// The `text` as `edit` leaves it, which gives nothing where it does not find what it is to change.
///
/// # Errors
/// [`TextRefused::LineEnds`] when it has to be changed and its lines end in two ways, as the editor ends
/// every line that it writes in one, and [`TextRefused::Unsafe`] when `edit` gives nothing.
pub fn edited(
    text: &str,
    edit: impl FnOnce(&mut DocumentMut) -> Option<()>,
) -> Result<String, TextRefused> {
    let plain = text.replace("\r\n", "\n");
    let Ok(mut document) = plain.parse::<DocumentMut>() else {
        return Err(TextRefused::Unsafe);
    };
    // The editor ends the last line too, also where the person did not.
    let as_it_was = document.to_string();
    if edit(&mut document).is_none() {
        return Err(TextRefused::Unsafe);
    }
    let edited = document.to_string();
    if edited == as_it_was {
        return Ok(text.to_owned());
    }
    let ends_as_on_windows = has_windows_ends(text);
    if ends_as_on_windows && text.replace("\r\n", "").contains('\n') {
        return Err(TextRefused::LineEnds);
    }
    Ok(if ends_as_on_windows {
        edited.replace('\n', "\r\n")
    } else {
        edited
    })
}

/// Whether lines of the `text` end as on Windows.
pub fn has_windows_ends(text: &str) -> bool {
    text.contains("\r\n")
}

/// The value that says `text`. In a file whose lines end `as_on_windows` one of several lines is written
/// on one: the ends of those lines would become part of it.
pub fn value_of(text: &str, as_on_windows: bool) -> Option<Value> {
    if as_on_windows && text.contains('\n') {
        // A text of JSON is one of TOML too, and has its line breaks as signs.
        serde_json::to_string(text).ok()?.parse().ok()
    } else {
        Some(Value::from(text))
    }
}

/// The SHA-256 of what `says` holds, in lowercase hexadecimal digits: what tells whether a file still says
/// the same, however it is written.
///
/// # Errors
/// The failure to write it as JSON, which is what is digested.
pub fn sha256_of(says: &impl Serialize) -> Result<String, serde_json::Error> {
    let digest = Sha256::digest(serde_json::to_vec(says)?);
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}
