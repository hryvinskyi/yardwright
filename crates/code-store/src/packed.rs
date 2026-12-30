//! The texts of facts as they stand in the database. They say the same words over and over, and
//! deflated they take a sixth of the space.

use std::io::{self, Read, Write};

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;

/// The longest text of facts that is kept, in bytes.
pub(crate) const MOST_TEXT_BYTES: usize = 64 * 1024 * 1024;

/// A text, deflated.
pub(crate) fn pack(text: &[u8]) -> io::Result<Vec<u8>> {
    let mut packed = DeflateEncoder::new(Vec::new(), Compression::default());
    packed.write_all(text)?;
    packed.finish()
}

/// The text again. A longer one than `most` bytes is an error, and no more than that is unpacked.
pub(crate) fn unpack(packed: &[u8], most: usize) -> io::Result<String> {
    String::from_utf8(unpack_bytes(packed, most)?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// The same of a text that need not be UTF-8.
pub(crate) fn unpack_bytes(packed: &[u8], most: usize) -> io::Result<Vec<u8>> {
    let limit = u64::try_from(most).unwrap_or(u64::MAX).saturating_add(1);
    let mut text = Vec::new();
    DeflateDecoder::new(packed)
        .take(limit)
        .read_to_end(&mut text)?;
    if text.len() > most {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the text is longer than it may be",
        ));
    }
    Ok(text)
}
