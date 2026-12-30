//! The texts of facts as they stand in the database. They say the same words over and over, and
//! deflated they take a sixth of the space.

use std::io::{self, Read, Write};

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;

/// The longest text of facts that is kept, in bytes.
pub(crate) const MOST_TEXT_BYTES: usize = 64 * 1024 * 1024;

/// A text, deflated.
pub(crate) fn pack(text: &str) -> io::Result<Vec<u8>> {
    let mut packed = DeflateEncoder::new(Vec::new(), Compression::default());
    packed.write_all(text.as_bytes())?;
    packed.finish()
}

/// The text again. A longer one than `most` bytes is an error, and no more than that is unpacked.
pub(crate) fn unpack(packed: &[u8], most: usize) -> io::Result<String> {
    let limit = u64::try_from(most).unwrap_or(u64::MAX).saturating_add(1);
    let mut text = String::new();
    DeflateDecoder::new(packed)
        .take(limit)
        .read_to_string(&mut text)?;
    if text.len() > most {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the text is longer than facts may be",
        ));
    }
    Ok(text)
}
