//! Short pieces of JSON, made small so that one of them alone is opened in less time than it takes to
//! find it.
//!
//! Each is short of words to refer back to, so all of them share a text of those that nearly every one
//! says.

use std::io;

use lz4_flex::block::{
    compress_prepend_size_with_dict, decompress_into_with_dict, uncompressed_size,
};
use rusqlite::Row;
use serde::de::DeserializeOwned;

use crate::codec::unreadable;
use crate::packed::MOST_TEXT_BYTES;

/// What the pieces have in common. It belongs to the layout: with another text, what was squeezed before
/// cannot be opened.
const COMMON: &[u8] = include_bytes!("layout/common.txt");

/// Makes a piece small.
pub(crate) fn squeeze(piece: &[u8]) -> Vec<u8> {
    compress_prepend_size_with_dict(piece, COMMON)
}

/// The piece again.
pub(crate) fn open(squeezed: &[u8]) -> io::Result<Vec<u8>> {
    let broken = |error| io::Error::new(io::ErrorKind::InvalidData, error);
    let (length, rest) = uncompressed_size(squeezed).map_err(broken)?;
    // The length is only what the bytes say.
    if length > MOST_TEXT_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the piece is longer than it may be",
        ));
    }
    let mut piece = vec![0; length];
    let written = decompress_into_with_dict(rest, &mut piece, COMMON).map_err(broken)?;
    if written != length {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the piece is shorter than it says",
        ));
    }
    Ok(piece)
}

/// The value of a column that holds squeezed JSON.
pub(crate) fn json<T: DeserializeOwned>(row: &Row<'_>, column: usize) -> rusqlite::Result<T> {
    let piece = open(row.get_ref(column)?.as_blob()?).map_err(unreadable)?;
    serde_json::from_slice(&piece).map_err(unreadable)
}
