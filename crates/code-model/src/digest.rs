//! Digests, by which the same thing is known again.

use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::Digest as _;
use sha2::Sha256;
use thiserror::Error;

/// A SHA-256 digest. In text and in JSON it is 64 lowercase hexadecimal digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Digest([u8; 32]);

/// Why a text is not a digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum DigestError {
    /// The text is not a digest written out.
    #[error("a digest is 64 lowercase hexadecimal digits")]
    Malformed,
}

/// Why something could not be written in the form its digest is taken of.
#[derive(Debug, Error)]
#[error("a value could not be written as JSON")]
pub struct EncodeError(#[from] pub(crate) serde_json::Error);

/// Takes the digest of several parts, each with its length, so that it also says where one part
/// ends and the next begins.
#[derive(Debug, Clone, Default)]
pub struct Digester(Sha256);

impl Digest {
    /// The digest of these bytes.
    pub fn of(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }

    /// Reads a digest that is written out.
    ///
    /// # Errors
    /// [`DigestError::Malformed`] when the text is anything but 64 lowercase hexadecimal digits.
    pub fn parse(value: &str) -> Result<Self, DigestError> {
        let digits = value.as_bytes();
        let mut bytes = [0; 32];
        if digits.len() != bytes.len() * 2 {
            return Err(DigestError::Malformed);
        }
        for (byte, pair) in bytes.iter_mut().zip(digits.as_chunks::<2>().0) {
            for digit in pair {
                let digit = match digit {
                    b'0'..=b'9' => digit - b'0',
                    b'a'..=b'f' => digit - b'a' + 10,
                    _ => return Err(DigestError::Malformed),
                };
                *byte = *byte << 4 | digit;
            }
        }
        Ok(Self(bytes))
    }

    /// The digest that has these bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The bytes of the digest.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Digest({self})")
    }
}

impl From<Digest> for String {
    fn from(digest: Digest) -> Self {
        digest.to_string()
    }
}

impl TryFrom<String> for Digest {
    type Error = DigestError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl std::str::FromStr for Digest {
    type Err = DigestError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl Digester {
    /// A digester that was given nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one part.
    pub fn part(&mut self, bytes: &[u8]) -> &mut Self {
        let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        self.0.update(length.to_be_bytes());
        self.0.update(bytes);
        self
    }

    /// Adds a number as one part.
    pub fn number(&mut self, number: u64) -> &mut Self {
        self.part(&number.to_be_bytes())
    }

    /// The digest of the parts so far.
    pub fn finish(self) -> Digest {
        Digest(self.0.finalize().into())
    }
}

/// The digest of a list whose order says nothing: the same rows give the same digest in whatever
/// order they come.
///
/// # Errors
/// [`EncodeError`] when a row cannot be written as JSON.
pub fn digest_of_rows<T: Serialize>(
    rows: impl IntoIterator<Item = T>,
) -> Result<Digest, EncodeError> {
    let mut written = rows
        .into_iter()
        .map(|row| serde_json::to_vec(&row))
        .collect::<Result<Vec<_>, _>>()?;
    written.sort_unstable();
    let mut digester = Digester::new();
    for row in &written {
        digester.part(row);
    }
    Ok(digester.finish())
}
