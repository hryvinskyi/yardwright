//! Reading a body that is one gzip member.

use std::io::Read;

use flate2::bufread::GzDecoder;

/// Why a body was not unpacked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// It holds more than it may.
    TooLarge,
    /// It is not one whole member with nothing behind it.
    NoMember,
}

/// The content of `sent`, of which no more than `most` bytes and one are ever unpacked.
///
/// # Errors
/// [`Refused`] for a content longer than `most`, and for anything but one member.
pub fn unpack(sent: &[u8], most: usize) -> Result<Vec<u8>, Refused> {
    let limit = u64::try_from(most).unwrap_or(u64::MAX).saturating_add(1);
    let mut member = GzDecoder::new(sent).take(limit);
    let mut content = Vec::new();
    member
        .read_to_end(&mut content)
        .map_err(|_| Refused::NoMember)?;
    if content.len() > most {
        return Err(Refused::TooLarge);
    }
    if member.into_inner().into_inner().is_empty() {
        Ok(content)
    } else {
        Err(Refused::NoMember)
    }
}
