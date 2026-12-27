//! A picture as a file: what its bytes are known by, how large it may be, and the commit it shows.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::commit::CommitSha;
use crate::text::{is_sha256, string_value};

/// What a picture is known by: the SHA-256 of its bytes, in 64 lowercase hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PictureDigest(String);

/// Why a text is no digest of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a picture is known by its SHA-256, 64 lowercase hexadecimal digits")]
pub struct PictureDigestError;

impl PictureDigest {
    /// Parses a digest.
    ///
    /// # Errors
    /// [`PictureDigestError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, PictureDigestError> {
        if is_sha256(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(PictureDigestError)
        }
    }
}

string_value!(PictureDigest, PictureDigestError);

/// The sides of a PNG picture, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PngSize {
    /// From its left edge to its right one.
    pub width: u32,
    /// From its upper edge to its lower one.
    pub height: u32,
}

impl PngSize {
    /// The longest side of a picture, in pixels.
    pub const MAX_SIDE: u32 = 20_000;

    /// What every PNG file begins with, up to the sides its header tells: the signature, then the
    /// length and the name of the header.
    const BEGINNING: [u8; 16] = *b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR";

    /// The sides that the header of `content` tells; `None` when it is no PNG file, or when a side has
    /// no pixel or more than [`PngSize::MAX_SIDE`]. Nothing behind the header is looked at.
    pub fn read(content: &[u8]) -> Option<Self> {
        let sides = content.strip_prefix(&Self::BEGINNING)?;
        let (width, sides) = sides.split_first_chunk()?;
        let (height, _) = sides.split_first_chunk()?;
        let size = Self {
            width: u32::from_be_bytes(*width),
            height: u32::from_be_bytes(*height),
        };
        size.is_shown().then_some(size)
    }

    fn is_shown(self) -> bool {
        let sides = 1..=Self::MAX_SIDE;
        sides.contains(&self.width) && sides.contains(&self.height)
    }
}

/// One picture: what its bytes are known by, how large it is, and the commit it shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "PictureFields", into = "PictureFields")]
pub struct Picture {
    sha256: PictureDigest,
    size: PngSize,
    bytes: u64,
    commit: CommitSha,
}

/// Why something told as a picture is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PictureError {
    /// A side of it has no pixel or too many.
    #[error(
        "`width` and `height` of a picture are 1 to {} pixels",
        PngSize::MAX_SIDE
    )]
    Sides,
    /// It holds nothing or too much.
    #[error("`size` of a picture is 1 to {} bytes", Picture::MAX_BYTES)]
    Bytes,
}

impl Picture {
    /// The largest picture, in bytes: 5 MiB.
    pub const MAX_BYTES: u64 = 5 * 1024 * 1024;

    /// The picture known by `sha256`, of `size` pixels and `bytes` bytes, that shows `commit`.
    ///
    /// # Errors
    /// [`PictureError`] when it is beyond a limit.
    pub fn new(
        sha256: PictureDigest,
        size: PngSize,
        bytes: u64,
        commit: CommitSha,
    ) -> Result<Self, PictureError> {
        if !size.is_shown() {
            return Err(PictureError::Sides);
        }
        if !(1..=Self::MAX_BYTES).contains(&bytes) {
            return Err(PictureError::Bytes);
        }
        Ok(Self {
            sha256,
            size,
            bytes,
            commit,
        })
    }

    /// What its bytes are known by.
    pub const fn sha256(&self) -> &PictureDigest {
        &self.sha256
    }

    /// Its sides.
    pub const fn size(&self) -> PngSize {
        self.size
    }

    /// How many bytes it has.
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The commit it shows.
    pub const fn commit(&self) -> &CommitSha {
        &self.commit
    }
}

/// A picture as it travels.
#[derive(Serialize, Deserialize)]
#[serde(expecting = "a picture")]
struct PictureFields {
    sha256: PictureDigest,
    width: u32,
    height: u32,
    size: u64,
    commit: CommitSha,
}

impl TryFrom<PictureFields> for Picture {
    type Error = PictureError;

    fn try_from(fields: PictureFields) -> Result<Self, Self::Error> {
        let size = PngSize {
            width: fields.width,
            height: fields.height,
        };
        Self::new(fields.sha256, size, fields.size, fields.commit)
    }
}

impl From<Picture> for PictureFields {
    fn from(picture: Picture) -> Self {
        Self {
            sha256: picture.sha256,
            width: picture.size.width,
            height: picture.size.height,
            size: picture.bytes,
            commit: picture.commit,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sides_of_a_picture_are_read_from_a_png_file_alone() {
        let png = |width: u32, height: u32| {
            let mut file = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
            file.extend(width.to_be_bytes());
            file.extend(height.to_be_bytes());
            file
        };
        let read = |content: &[u8]| PngSize::read(content).map(|size| (size.width, size.height));
        assert_eq!(read(&png(1440, 900)), Some((1440, 900)));
        assert_eq!(read(&png(1, 20_000)), Some((1, 20_000)));
        for (width, height) in [(0, 900), (1440, 0), (20_001, 900), (1440, 20_001)] {
            assert_eq!(read(&png(width, height)), None, "{width} by {height}");
        }
        assert_eq!(read(&png(1440, 900)[..23]), None, "the header breaks off");
        let mut other = png(1440, 900);
        other[12] = b'X';
        assert_eq!(read(&other), None, "it begins with another part");
        assert_eq!(read(b"<!doctype html><title>Not found</title>"), None);
    }
}
